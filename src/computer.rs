// Computer use, the server side. `drift.exe --computer-use-mcp --agent <name>` is started by Claude Code and
// speaks MCP (JSON-RPC 2.0, one message per line) over stdio. It acts on this PC: screenshots, mouse, keyboard.
// The stdin loop runs on a background thread. The main thread waits for the first action, then runs the
// overlay (cu_overlay.rs), because winit needs the main thread. Shared state: cu_state.rs.
// Owner: Worker 1.
use crate::cu_state::{self, CuAction, CuState, Shared};
use image::{imageops::FilterType, DynamicImage, ImageFormat, RgbaImage};
use serde_json::{json, Value};
use std::ffi::c_void;
use std::io::{BufRead, Cursor, Write};
use std::time::{Duration, Instant};

const PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_SHOT_WIDTH: u32 = 1280;
const POINTER_SETTLE: Duration = Duration::from_millis(250);
// Typing: the pause after each key. It was 4 ms. 1 ms is a guess (not yet tried in real apps): raise it here if an app drops or repeats letters.
const TYPE_PAUSE: Duration = Duration::from_millis(1);
// Dragging: hold a moment after the press, glide in steps, wait a moment on the drop target before releasing.
const DRAG_HOLD: Duration = Duration::from_millis(60);
const DRAG_DWELL: Duration = Duration::from_millis(100);
const DRAG_STEP: Duration = Duration::from_millis(10);
const DRAG_BASE_SECS: f64 = 0.2;
const DRAG_PX_PER_SEC: f64 = 1500.0;
const DRAG_MAX_SECS: f64 = 1.2;
const MAX_WAIT_SECS: f64 = 5.0;
const MAX_NOTCHES: f64 = 50.0;
const STOPPED: &str = "The person stopped computer use (Esc).";

const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12; // Alt
const VK_ESCAPE: u16 = 0x1B;
const VK_LWIN: u16 = 0x5B;

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SRCCOPY: u32 = 0x00CC_0020;
const DIB_RGB_COLORS: u32 = 0;
const DPI_AWARENESS_PER_MONITOR_V2: isize = -4;

// Win32, declared by hand (user32 and gdi32 are linked already; no extra crate).
#[link(name = "user32")]
extern "system" {
    #[link_name = "GetDC"]
    fn get_dc(hwnd: isize) -> isize;
    #[link_name = "ReleaseDC"]
    fn release_dc(hwnd: isize, hdc: isize) -> i32;
    #[link_name = "GetSystemMetrics"]
    fn get_system_metrics(index: i32) -> i32;
    #[link_name = "SetCursorPos"]
    fn set_cursor_pos(x: i32, y: i32) -> i32;
    #[link_name = "SendInput"]
    fn send_input(count: u32, inputs: *const Input, size: i32) -> u32;
    #[link_name = "GetAsyncKeyState"]
    fn get_async_key_state(vkey: i32) -> i16;
    #[link_name = "SetProcessDpiAwarenessContext"]
    fn set_process_dpi_awareness_context(value: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    #[link_name = "CreateCompatibleDC"]
    fn create_compatible_dc(hdc: isize) -> isize;
    #[link_name = "CreateCompatibleBitmap"]
    fn create_compatible_bitmap(hdc: isize, width: i32, height: i32) -> isize;
    #[link_name = "SelectObject"]
    fn select_object(hdc: isize, obj: isize) -> isize;
    #[link_name = "BitBlt"]
    fn bit_blt(dst: isize, x: i32, y: i32, w: i32, h: i32, src: isize, sx: i32, sy: i32, rop: u32) -> i32;
    #[link_name = "GetDIBits"]
    fn get_di_bits(hdc: isize, bitmap: isize, start: u32, lines: u32, bits: *mut c_void, info: *mut BitmapInfo, usage: u32) -> i32;
    #[link_name = "DeleteObject"]
    fn delete_object(obj: isize) -> i32;
    #[link_name = "DeleteDC"]
    fn delete_dc(hdc: isize) -> i32;
}

// SendInput structures. Layout matches the Win32 INPUT on 64-bit and 32-bit Windows.
#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)] // the fields are read by Windows, not by Rust
struct MouseInput {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct KeyInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union InputData {
    mouse: MouseInput,
    key: KeyInput,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Input {
    kind: u32,
    data: InputData,
}

impl Input {
    fn mouse(flags: u32, mouse_data: u32) -> Input {
        Input {
            kind: INPUT_MOUSE,
            data: InputData { mouse: MouseInput { dx: 0, dy: 0, mouse_data, flags, time: 0, extra: 0 } },
        }
    }

    fn keyboard(vk: u16, scan: u16, flags: u32) -> Input {
        Input {
            kind: INPUT_KEYBOARD,
            data: InputData { key: KeyInput { vk, scan, flags, time: 0, extra: 0 } },
        }
    }
}

#[repr(C)]
#[allow(dead_code)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels: i32,
    y_pels: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct BitmapInfo {
    header: BitmapInfoHeader,
}

/// Runs the server until its input closes. Returns the process exit code.
pub fn serve(agent: &str) -> i32 {
    // Real pixels everywhere: screenshots, SetCursorPos and the overlay all use the same coordinates.
    unsafe {
        set_process_dpi_awareness_context(DPI_AWARENESS_PER_MONITOR_V2);
    }
    let state = cu_state::new_shared(agent);

    {
        let state = state.clone();
        std::thread::spawn(move || watch_escape(state));
    }
    {
        let state = state.clone();
        std::thread::spawn(move || read_requests(state));
    }

    // Wait for the first action, then hand the main thread to the overlay. No action means no overlay.
    loop {
        let (active, done) = {
            let s = lock(&state);
            (s.active, s.done)
        };
        if active {
            break;
        }
        if done {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = crate::cu_overlay::run(state.clone());

    // The overlay closed or failed: keep serving until the input closes.
    while !lock(&state).done {
        std::thread::sleep(Duration::from_millis(30));
    }
    0
}

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, CuState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads one JSON-RPC message per line from stdin until it closes, then marks the session done.
fn read_requests(state: Shared) {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(line, &state) {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
    lock(&state).done = true;
}

/// Esc stops computer use. Only a press after the first action counts, so an old press never stops a new run.
fn watch_escape(state: Shared) {
    let mut was_down = is_down(VK_ESCAPE);
    loop {
        {
            let mut s = lock(&state);
            if s.done || s.stopped {
                break;
            }
            let down = is_down(VK_ESCAPE);
            if down && !was_down && s.active {
                s.stopped = true;
                s.action = CuAction::Idle;
                s.label = "Stopped".to_string();
            }
            was_down = down;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn is_down(vk: u16) -> bool {
    (unsafe { get_async_key_state(vk as i32) } as u16 & 0x8000) != 0
}

// ---- JSON-RPC / MCP ----

/// Handles one line of input. Returns the reply line, or None when no reply is due.
pub fn handle_line(line: &str, state: &Shared) -> Option<String> {
    // Some senders put a byte-order mark (an invisible U+FEFF) before the first line. Skip it.
    let line = line.trim_start_matches('\u{feff}');
    match serde_json::from_str::<Value>(line) {
        Ok(msg) => handle_message(&msg, state).map(|reply| reply.to_string()),
        Err(e) => Some(
            json!({"jsonrpc": "2.0", "id": Value::Null, "error": {"code": -32700, "message": format!("Parse error: {e}")}})
                .to_string(),
        ),
    }
}

/// Handles one parsed message. Notifications (no id) and responses (no method) get no reply.
pub fn handle_message(msg: &Value, state: &Shared) -> Option<Value> {
    let method = msg.get("method")?.as_str()?;
    let id = msg.get("id")?.clone();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let outcome: Result<Value, (i64, String)> = match method {
        "initialize" => Ok(initialize_result(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_defs()})),
        "tools/call" => tools_call(&params, state),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };
    Some(match outcome {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

fn initialize_result(params: &Value) -> Value {
    let version = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "drift-computer", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "Use the computer on the person's behalf. Take a screenshot first, then act. \
x and y are pixels of the latest screenshot. The person can press Esc to stop you; after that every call fails."
    })
}

fn tools_call(params: &Value, state: &Shared) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "Missing tool name.".to_string()))?;
    let known = tool_defs()
        .as_array()
        .is_some_and(|tools| tools.iter().any(|t| t["name"] == name));
    if !known {
        return Err((-32602, format!("Unknown tool: {name}")));
    }
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    Ok(match run_tool(name, &args, state) {
        Ok(content) => json!({"content": content, "isError": false}),
        Err(message) => json!({"content": [text_block(message)], "isError": true}),
    })
}

fn tool_defs() -> Value {
    let pt = |desc: &str| json!({"type": "number", "description": desc});
    json!([
        {
            "name": "screenshot",
            "description": "Take a picture of the main screen. Use it before clicking, to see where things are. Returns the picture and its size.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "left_click",
            "description": "Click the left mouse button at x, y (pixels of the latest screenshot).",
            "inputSchema": {"type": "object", "properties": {"x": pt("x in screenshot pixels"), "y": pt("y in screenshot pixels")}, "required": ["x", "y"]}
        },
        {
            "name": "double_click",
            "description": "Double-click the left mouse button at x, y (pixels of the latest screenshot).",
            "inputSchema": {"type": "object", "properties": {"x": pt("x in screenshot pixels"), "y": pt("y in screenshot pixels")}, "required": ["x", "y"]}
        },
        {
            "name": "right_click",
            "description": "Click the right mouse button at x, y (pixels of the latest screenshot).",
            "inputSchema": {"type": "object", "properties": {"x": pt("x in screenshot pixels"), "y": pt("y in screenshot pixels")}, "required": ["x", "y"]}
        },
        {
            "name": "move",
            "description": "Move the mouse pointer to x, y without clicking (pixels of the latest screenshot).",
            "inputSchema": {"type": "object", "properties": {"x": pt("x in screenshot pixels"), "y": pt("y in screenshot pixels")}, "required": ["x", "y"]}
        },
        {
            "name": "drag",
            "description": "Press the left button at x, y, drag to x2, y2, and release. Coordinates are screenshot pixels.",
            "inputSchema": {"type": "object", "properties": {
                "x": pt("start x in screenshot pixels"), "y": pt("start y in screenshot pixels"),
                "x2": pt("end x in screenshot pixels"), "y2": pt("end y in screenshot pixels")
            }, "required": ["x", "y", "x2", "y2"]}
        },
        {
            "name": "type",
            "description": "Type text into the window that has focus. Use key for Enter, Tab and shortcuts.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string", "description": "The text to type"}}, "required": ["text"]}
        },
        {
            "name": "key",
            "description": "Press a key or a shortcut, e.g. enter, tab, esc, ctrl+s, alt+tab, shift+f5, pagedown.",
            "inputSchema": {"type": "object", "properties": {"key": {"type": "string", "description": "Key name, optionally with modifiers joined by +"}}, "required": ["key"]}
        },
        {
            "name": "scroll",
            "description": "Scroll at x, y. amount is in notches: positive scrolls up, negative scrolls down.",
            "inputSchema": {"type": "object", "properties": {
                "x": pt("x in screenshot pixels"), "y": pt("y in screenshot pixels"),
                "amount": {"type": "number", "description": "Notches; positive up, negative down"}
            }, "required": ["x", "y", "amount"]}
        },
        {
            "name": "wait",
            "description": "Wait up to 5 seconds, e.g. for a page or an app to load.",
            "inputSchema": {"type": "object", "properties": {"seconds": {"type": "number", "description": "0 to 5"}}, "required": ["seconds"]}
        }
    ])
}

fn text_block(s: String) -> Value {
    json!({"type": "text", "text": s})
}

// ---- Tools ----

fn run_tool(name: &str, args: &Value, state: &Shared) -> Result<Vec<Value>, String> {
    if lock(state).stopped {
        return Err(STOPPED.to_string());
    }
    match name {
        "screenshot" => screenshot(state),
        "left_click" => click(state, args, Button::Left, 1),
        "double_click" => click(state, args, Button::Left, 2),
        "right_click" => click(state, args, Button::Right, 1),
        "move" => move_pointer(state, args),
        "drag" => drag(state, args),
        "type" => type_text(state, args),
        "key" => press_keys(state, args),
        "scroll" => scroll(state, args),
        "wait" => wait(state, args),
        other => Err(format!("Unknown tool: {other}")),
    }
}

#[derive(Clone, Copy)]
enum Button {
    Left,
    Right,
}

fn screenshot(state: &Shared) -> Result<Vec<Value>, String> {
    update(state, CuAction::Screenshot, "Looking at the screen", None)?;
    let real = screen_size()?;
    let shot = shot_size(real.0, real.1);
    let pixels = capture(real)?;
    let picture = if shot == real {
        pixels
    } else {
        image::imageops::resize(&pixels, shot.0, shot.1, FilterType::Triangle)
    };
    let png = encode_png(picture)?;
    Ok(vec![
        json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}),
        text_block(format!(
            "Screenshot {}x{} (the screen is {}x{}). Give x and y in this picture's pixels.",
            shot.0, shot.1, real.0, real.1
        )),
    ])
}

fn click(state: &Shared, args: &Value, button: Button, times: u32) -> Result<Vec<Value>, String> {
    let (x, y) = point(args)?;
    let (action, label) = match (button, times) {
        (Button::Right, _) => (CuAction::RightClick, "Right-clicking"),
        (_, 2) => (CuAction::DoubleClick, "Double-clicking"),
        _ => (CuAction::Click, "Clicking"),
    };
    aim(state, action, label, x, y)?;
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    };
    let mut events = Vec::new();
    for _ in 0..times {
        events.push(Input::mouse(down, 0));
        events.push(Input::mouse(up, 0));
    }
    send(&events)?;
    lock(state).clicks += times as u64;
    let kind = match (button, times) {
        (Button::Right, _) => "Right click",
        (_, 2) => "Double click",
        _ => "Left click",
    };
    Ok(vec![text_block(format!("{kind} at {}.", spot(x, y)))])
}

fn move_pointer(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let (x, y) = point(args)?;
    aim(state, CuAction::Move, "Moving pointer", x, y)?;
    Ok(vec![text_block(format!("Moved the pointer to {}.", spot(x, y)))])
}

fn drag(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let (x, y) = point(args)?;
    let (x2, y2) = (number(args, "x2")?, number(args, "y2")?);
    let real = screen_size()?;
    let end = to_real(x2, y2, shot_size(real.0, real.1), real);
    // Getting to the start is a plain move. The action becomes Drag once the button is down (see drag_motion).
    let start = aim(state, CuAction::Move, "Dragging", x, y)?;
    send(&[Input::mouse(MOUSEEVENTF_LEFTDOWN, 0)])?;
    let moved = drag_motion(state, start, end);
    // Always release the button, even when the drag was stopped halfway.
    let released = send(&[Input::mouse(MOUSEEVENTF_LEFTUP, 0)]);
    moved?;
    released?;
    Ok(vec![text_block(format!("Dragged from {} to {}.", spot(x, y), spot(x2, y2)))])
}

/// What happens while the button is down: a short hold, a glide to the end, a short wait on the drop target.
fn drag_motion(state: &Shared, start: (i32, i32), end: (i32, i32)) -> Result<(), String> {
    update(state, CuAction::Drag, "Dragging", None)?;
    nap(state, DRAG_HOLD)?;
    glide(state, start, end)?;
    nap(state, DRAG_DWELL)
}

/// Moves the real pointer from `from` to `to` in small eased steps, so the app under it sees a drag and not a
/// jump. The overlay's cursor is set to every step, so it stays on the real pointer. Esc stops it at a step.
fn glide(state: &Shared, from: (i32, i32), to: (i32, i32)) -> Result<(), String> {
    let distance = ((to.0 - from.0) as f64).hypot((to.1 - from.1) as f64);
    let steps = (drag_duration(distance).as_secs_f64() / DRAG_STEP.as_secs_f64()).round() as usize;
    let begun = Instant::now();
    for (i, (x, y)) in drag_path(from, to, steps).into_iter().enumerate() {
        // Aim at a step's due time, not "a step after the last one", so slow calls don't stretch the drag.
        std::thread::sleep((begun + DRAG_STEP * (i as u32 + 1)).saturating_duration_since(Instant::now()));
        track(state, (x, y))?;
        if unsafe { set_cursor_pos(x, y) } == 0 {
            return Err("Windows did not move the pointer.".to_string());
        }
    }
    Ok(())
}

fn type_text(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let typed = str_arg(args, "text")?;
    update(state, CuAction::Type, "Typing", None)?;
    // One character (its key down and key up) per call, with a short pause: sent all at once, apps such as
    // Notepad repeat the last character. Esc is checked before every key, so it stops a long text at once.
    let events = text_events(typed);
    for keystroke in events.chunks(2) {
        if lock(state).stopped {
            return Err(STOPPED.to_string());
        }
        send(keystroke)?;
        std::thread::sleep(TYPE_PAUSE);
    }
    Ok(vec![text_block(format!("Typed {} characters.", typed.chars().count()))])
}

fn press_keys(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let spec = str_arg(args, "key")?;
    let combo = parse_combo(spec)?;
    update(state, CuAction::Key, "Pressing keys", None)?;
    let mut events = Vec::new();
    for &m in &combo.modifiers {
        events.push(key_input(m, true));
    }
    events.push(key_input(combo.key, true));
    events.push(key_input(combo.key, false));
    for &m in combo.modifiers.iter().rev() {
        events.push(key_input(m, false));
    }
    send(&events)?;
    Ok(vec![text_block(format!("Pressed {spec}."))])
}

fn scroll(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let (x, y) = point(args)?;
    let amount = number(args, "amount")?.round().clamp(-MAX_NOTCHES, MAX_NOTCHES) as i32;
    aim(state, CuAction::Scroll, "Scrolling", x, y)?;
    // One notch is WHEEL_DELTA (120). Positive turns the wheel forward, which scrolls up.
    send(&[Input::mouse(MOUSEEVENTF_WHEEL, (amount * 120) as u32)])?;
    Ok(vec![text_block(format!("Scrolled {amount} notches at {}.", spot(x, y)))])
}

fn wait(state: &Shared, args: &Value) -> Result<Vec<Value>, String> {
    let secs = number(args, "seconds")?;
    if !(0.0..=MAX_WAIT_SECS).contains(&secs) {
        return Err(format!("seconds must be between 0 and {MAX_WAIT_SECS}."));
    }
    update(state, CuAction::Wait, "Waiting", None)?;
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        if lock(state).stopped {
            return Err(STOPPED.to_string());
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
    Ok(vec![text_block(format!("Waited {secs} seconds."))])
}

// ---- Argument helpers ----

fn number(args: &Value, key: &str) -> Result<f64, String> {
    args.get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{key} is required (a number)."))
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} is required (a string)."))
}

fn point(args: &Value) -> Result<(f64, f64), String> {
    Ok((number(args, "x")?, number(args, "y")?))
}

fn spot(x: f64, y: f64) -> String {
    format!("{}, {}", x.round() as i64, y.round() as i64)
}

// ---- Coordinates ----

/// The size of the screenshot: the screen itself, scaled down to at most MAX_SHOT_WIDTH wide.
pub fn shot_size(real_w: u32, real_h: u32) -> (u32, u32) {
    if real_w <= MAX_SHOT_WIDTH {
        return (real_w, real_h);
    }
    let h = (real_h as f64 * MAX_SHOT_WIDTH as f64 / real_w as f64).round() as u32;
    (MAX_SHOT_WIDTH, h.max(1))
}

/// Turns a point in screenshot pixels into real screen pixels, clamped to the screen.
pub fn to_real(x: f64, y: f64, shot: (u32, u32), real: (u32, u32)) -> (i32, i32) {
    let rx = (x * real.0 as f64 / shot.0 as f64).round().clamp(0.0, (real.0 - 1) as f64);
    let ry = (y * real.1 as f64 / shot.1 as f64).round().clamp(0.0, (real.1 - 1) as f64);
    (rx as i32, ry as i32)
}

/// How long a drag over `distance` real pixels takes: 0.2 s plus 1 s per 1500 px, at most 1.2 s.
pub fn drag_duration(distance: f64) -> Duration {
    Duration::from_secs_f64((DRAG_BASE_SECS + distance / DRAG_PX_PER_SEC).min(DRAG_MAX_SECS))
}

/// 0 → 1, slow at both ends and fastest in the middle (a hand picking something up and putting it down).
fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The pointer positions of a straight drag from `from` to `to`, `steps` of them, eased. `from` itself is left
/// out (the pointer is already there) and the last one is exactly `to`. Empty when there is nowhere to go.
pub fn drag_path(from: (i32, i32), to: (i32, i32), steps: usize) -> Vec<(i32, i32)> {
    if from == to {
        return Vec::new();
    }
    let steps = steps.max(2);
    (1..=steps)
        .map(|i| {
            let k = smoothstep(i as f64 / steps as f64);
            let at = |a: i32, b: i32| (a as f64 + (b - a) as f64 * k).round() as i32;
            (at(from.0, to.0), at(from.1, to.1))
        })
        .collect()
}

fn screen_size() -> Result<(u32, u32), String> {
    let w = unsafe { get_system_metrics(SM_CXSCREEN) };
    let h = unsafe { get_system_metrics(SM_CYSCREEN) };
    if w <= 0 || h <= 0 {
        return Err("Could not read the screen size.".to_string());
    }
    Ok((w as u32, h as u32))
}

// ---- Overlay state and pointer movement ----

/// Records the latest action for the overlay. Refused once the person has pressed Esc.
fn update(state: &Shared, action: CuAction, label: &str, cursor: Option<(i32, i32)>) -> Result<(), String> {
    let mut s = lock(state);
    if s.stopped {
        return Err(STOPPED.to_string());
    }
    s.active = true;
    s.action = action;
    s.label = label.to_string();
    s.last_at = crate::model::now_secs();
    if let Some((x, y)) = cursor {
        s.cursor = Some((x as f32, y as f32));
    }
    Ok(())
}

/// Puts the overlay's cursor on `pos` (real pixels) without counting a new action, so the lights don't pulse
/// at every step of a drag. Refused once the person has pressed Esc.
fn track(state: &Shared, pos: (i32, i32)) -> Result<(), String> {
    let mut s = lock(state);
    if s.stopped {
        return Err(STOPPED.to_string());
    }
    s.cursor = Some((pos.0 as f32, pos.1 as f32));
    Ok(())
}

/// Sleeps `d`, then fails if the person pressed Esc meanwhile.
fn nap(state: &Shared, d: Duration) -> Result<(), String> {
    std::thread::sleep(d);
    if lock(state).stopped {
        return Err(STOPPED.to_string());
    }
    Ok(())
}

/// Moves the pointer to x, y (screenshot pixels). The overlay's cursor goes there first and glides,
/// then the real pointer moves. Returns the real position.
fn aim(state: &Shared, action: CuAction, label: &str, x: f64, y: f64) -> Result<(i32, i32), String> {
    let real = screen_size()?;
    let (rx, ry) = to_real(x, y, shot_size(real.0, real.1), real);
    update(state, action, label, Some((rx, ry)))?;
    std::thread::sleep(POINTER_SETTLE);
    if lock(state).stopped {
        return Err(STOPPED.to_string());
    }
    if unsafe { set_cursor_pos(rx, ry) } == 0 {
        return Err("Windows did not move the pointer.".to_string());
    }
    Ok((rx, ry))
}

// ---- Input ----

fn send(inputs: &[Input]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { send_input(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<Input>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows did not accept the input. A window that runs as administrator can't be controlled.".to_string())
    }
}

fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C)
}

fn key_input(vk: u16, down: bool) -> Input {
    let mut flags = if is_extended(vk) { KEYEVENTF_EXTENDEDKEY } else { 0 };
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    Input::keyboard(vk, 0, flags)
}

/// Keystrokes for text. Enter and Tab are sent as keys; other characters go in as Unicode.
fn text_events(text: &str) -> Vec<Input> {
    let mut out = Vec::new();
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => {
                out.push(key_input(VK_RETURN, true));
                out.push(key_input(VK_RETURN, false));
            }
            '\t' => {
                out.push(key_input(VK_TAB, true));
                out.push(key_input(VK_TAB, false));
            }
            _ => {
                let mut units = [0u16; 2];
                for unit in ch.encode_utf16(&mut units).iter().copied() {
                    out.push(Input::keyboard(0, unit, KEYEVENTF_UNICODE));
                    out.push(Input::keyboard(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
struct Combo {
    modifiers: Vec<u16>,
    key: u16,
}

/// Parses "ctrl+s", "enter", "alt+tab", "CTRL+SHIFT+F5" into virtual-key codes.
fn parse_combo(spec: &str) -> Result<Combo, String> {
    let names: Vec<String> = spec
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    let Some((key_name, mod_names)) = names.split_last() else {
        return Err("The key is empty. Use a name like enter, esc or ctrl+s.".to_string());
    };
    let modifiers = mod_names
        .iter()
        .map(|m| modifier_vk(m).ok_or_else(|| format!("Unknown modifier: {m}")))
        .collect::<Result<Vec<u16>, String>>()?;
    let key = key_vk(key_name).ok_or_else(|| format!("Unknown key: {key_name}"))?;
    Ok(Combo { modifiers, key })
}

fn modifier_vk(name: &str) -> Option<u16> {
    match name {
        "ctrl" | "control" => Some(VK_CONTROL),
        "alt" => Some(VK_MENU),
        "shift" => Some(VK_SHIFT),
        "win" | "windows" | "meta" | "super" => Some(VK_LWIN),
        _ => None,
    }
}

fn key_vk(name: &str) -> Option<u16> {
    if let Some(vk) = modifier_vk(name).or_else(|| named_key(name)) {
        return Some(vk);
    }
    let bytes = name.as_bytes();
    if let [c] = bytes {
        if c.is_ascii_lowercase() {
            return Some((c - b'a') as u16 + 0x41);
        }
        if c.is_ascii_digit() {
            return Some((c - b'0') as u16 + 0x30);
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=12).contains(&n) {
            return Some(0x6F + n); // F1 is 0x70
        }
    }
    None
}

fn named_key(name: &str) -> Option<u16> {
    Some(match name {
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" => 0x20,
        "backspace" | "back" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "capslock" => 0x14,
        "plus" => 0xBB,
        "minus" => 0xBD,
        "comma" => 0xBC,
        "period" => 0xBE,
        _ => return None,
    })
}

// ---- Screen capture ----

/// Copies the screen (real pixels) into an RGBA image.
fn capture(size: (u32, u32)) -> Result<RgbaImage, String> {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let mut bgra = vec![0u8; size.0 as usize * size.1 as usize * 4];
    let mut info = BitmapInfo {
        header: BitmapInfoHeader {
            size: 40,
            width: w,
            height: -h, // negative: rows run top to bottom
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_pels: 0,
            y_pels: 0,
            clr_used: 0,
            clr_important: 0,
        },
    };
    let (copied, lines) = unsafe {
        let screen = get_dc(0);
        if screen == 0 {
            return Err("Could not open the screen.".to_string());
        }
        let memory = create_compatible_dc(screen);
        let bitmap = create_compatible_bitmap(screen, w, h);
        let previous = select_object(memory, bitmap);
        let copied = bit_blt(memory, 0, 0, w, h, screen, 0, 0, SRCCOPY);
        let lines = get_di_bits(memory, bitmap, 0, h as u32, bgra.as_mut_ptr() as *mut c_void, &mut info, DIB_RGB_COLORS);
        select_object(memory, previous);
        delete_object(bitmap);
        delete_dc(memory);
        release_dc(0, screen);
        (copied, lines)
    };
    if copied == 0 || lines == 0 {
        return Err("Could not read the screen.".to_string());
    }
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2); // BGRA to RGBA
        px[3] = 255;
    }
    RgbaImage::from_raw(size.0, size.1, bgra).ok_or_else(|| "Could not read the screen.".to_string())
}

fn encode_png(picture: RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(picture)
        .write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| format!("Could not encode the picture: {e}"))?;
    Ok(buf.into_inner())
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Shared {
        cu_state::new_shared("thinke")
    }

    #[test]
    fn combo_parses_shortcuts_and_names() {
        assert_eq!(parse_combo("ctrl+s").unwrap(), Combo { modifiers: vec![0x11], key: 0x53 });
        assert_eq!(parse_combo("enter").unwrap(), Combo { modifiers: vec![], key: 0x0D });
        assert_eq!(parse_combo("alt+tab").unwrap(), Combo { modifiers: vec![0x12], key: 0x09 });
        assert_eq!(parse_combo("CTRL+SHIFT+F5").unwrap(), Combo { modifiers: vec![0x11, 0x10], key: 0x74 });
        assert_eq!(parse_combo("win+1").unwrap(), Combo { modifiers: vec![0x5B], key: 0x31 });
        assert_eq!(parse_combo("ctrl++").unwrap(), Combo { modifiers: vec![], key: 0x11 });
    }

    #[test]
    fn combo_rejects_unknown_and_empty() {
        assert_eq!(parse_combo("ctrl+banana").unwrap_err(), "Unknown key: banana");
        assert_eq!(parse_combo("hyper+s").unwrap_err(), "Unknown modifier: hyper");
        assert!(parse_combo("  ").is_err());
    }

    #[test]
    fn screenshot_scales_to_at_most_1280_wide() {
        assert_eq!(shot_size(2560, 1440), (1280, 720));
        assert_eq!(shot_size(1920, 1080), (1280, 720));
        assert_eq!(shot_size(1280, 800), (1280, 800));
        assert_eq!(shot_size(1024, 768), (1024, 768));
    }

    #[test]
    fn screenshot_points_scale_back_to_real_pixels() {
        assert_eq!(to_real(640.0, 360.0, (1280, 720), (2560, 1440)), (1280, 720));
        assert_eq!(to_real(0.0, 0.0, (1280, 720), (1920, 1080)), (0, 0));
        // The far corner stays on the screen.
        assert_eq!(to_real(1279.0, 719.0, (1280, 720), (1920, 1080)), (1919, 1079));
        // Points outside the picture are clamped to the screen.
        assert_eq!(to_real(-5.0, 5000.0, (1280, 720), (1920, 1080)), (0, 1079));
    }

    #[test]
    fn drag_path_ends_exactly_on_the_target_and_never_overshoots() {
        let path = drag_path((100, 400), (900, 100), 40);
        assert_eq!(path.len(), 40);
        assert_eq!(*path.last().unwrap(), (900, 100));
        // x only goes up, y only goes down, and both stay between the two points.
        assert!(path.windows(2).all(|w| w[0].0 <= w[1].0 && w[0].1 >= w[1].1));
        assert!(path.iter().all(|&(x, y)| (100..=900).contains(&x) && (100..=400).contains(&y)));
        // Backwards works the same way.
        let back = drag_path((900, 100), (100, 400), 40);
        assert_eq!(*back.last().unwrap(), (100, 400));
        assert!(back.iter().all(|&(x, y)| (100..=900).contains(&x) && (100..=400).contains(&y)));
    }

    #[test]
    fn drag_path_eases_in_and_out() {
        let path = drag_path((0, 0), (1000, 0), 100);
        let gap = |i: usize| path[i].0 - if i == 0 { 0 } else { path[i - 1].0 };
        // The first and last steps are small, the middle ones are big.
        assert!(gap(0) < 3 && gap(99) < 3, "slow at both ends: {} and {}", gap(0), gap(99));
        assert!(gap(50) > 10, "fast in the middle: {}", gap(50));
        // The first step stays inside a typical drag threshold (4 px), so the app sees the pointer leave smoothly.
        assert!(path[0].0 < 4);
    }

    #[test]
    fn drag_path_handles_no_distance_and_tiny_distances() {
        assert!(drag_path((50, 50), (50, 50), 40).is_empty());
        // Always at least two points, and the last is the target, even for a 1 px drag.
        let tiny = drag_path((50, 50), (51, 50), 40);
        assert_eq!(*tiny.last().unwrap(), (51, 50));
        assert_eq!(drag_path((0, 0), (10, 0), 0).len(), 2);
    }

    #[test]
    fn drag_takes_longer_the_further_it_goes_but_never_more_than_1_2_seconds() {
        assert!(drag_duration(0.0) >= Duration::from_millis(200));
        assert!(drag_duration(300.0) < drag_duration(900.0));
        assert_eq!(drag_duration(1500.0), Duration::from_secs_f64(1.2));
        assert_eq!(drag_duration(100_000.0), Duration::from_secs_f64(1.2));
    }

    #[test]
    fn stopped_session_refuses_drag_and_typing_without_touching_input() {
        let state = fresh();
        state.lock().unwrap().stopped = true;
        for (tool, args) in [("drag", json!({"x": 1, "y": 1, "x2": 9, "y2": 9})), ("type", json!({"text": "hello"}))] {
            let msg = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": tool, "arguments": args}});
            let reply = handle_message(&msg, &state).unwrap();
            assert_eq!(reply["result"]["isError"], true, "{tool}");
            assert_eq!(reply["result"]["content"][0]["text"], STOPPED, "{tool}");
        }
    }

    #[test]
    fn tracking_moves_the_overlay_cursor_without_a_new_action() {
        let state = fresh();
        lock(&state).last_at = 5.0;
        track(&state, (120, 80)).unwrap();
        let s = lock(&state);
        assert_eq!(s.cursor, Some((120.0, 80.0)));
        assert_eq!(s.last_at, 5.0, "no pulse at every step");
        drop(s);
        lock(&state).stopped = true;
        assert_eq!(track(&state, (1, 1)).unwrap_err(), STOPPED);
        assert_eq!(lock(&state).cursor, Some((120.0, 80.0)), "a stopped session doesn't move the cursor");
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn initialize_replies_with_capabilities_and_name() {
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}});
        let reply = handle_message(&msg, &fresh()).unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        assert_eq!(reply["result"]["serverInfo"]["name"], "drift-computer");
    }

    #[test]
    fn tools_list_names_every_tool_with_a_schema() {
        let msg = json!({"jsonrpc": "2.0", "id": "a", "method": "tools/list"});
        let reply = handle_message(&msg, &fresh()).unwrap();
        let names: Vec<&str> = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                assert!(t["inputSchema"]["type"] == "object");
                t["name"].as_str().unwrap()
            })
            .collect();
        assert_eq!(
            names,
            ["screenshot", "left_click", "double_click", "right_click", "move", "drag", "type", "key", "scroll", "wait"]
        );
    }

    #[test]
    fn unknown_method_gets_method_not_found() {
        let msg = json!({"jsonrpc": "2.0", "id": 7, "method": "resources/nothing"});
        let reply = handle_message(&msg, &fresh()).unwrap();
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["error"]["code"], -32601);
    }

    #[test]
    fn a_byte_order_mark_before_the_first_line_is_ignored() {
        let state = fresh();
        let reply = handle_line("\u{feff}{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}", &state).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["id"], 1);
        assert!(reply.get("error").is_none());
    }

    #[test]
    fn notifications_and_bad_json_are_handled() {
        let state = fresh();
        assert!(handle_message(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &state).is_none());
        let bad = handle_line("{not json", &state).unwrap();
        let bad: Value = serde_json::from_str(&bad).unwrap();
        assert_eq!(bad["error"]["code"], -32700);
    }

    #[test]
    fn stopped_session_refuses_tools_without_touching_input() {
        let state = fresh();
        state.lock().unwrap().stopped = true;
        let msg = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "left_click", "arguments": {"x": 10, "y": 10}}});
        let reply = handle_message(&msg, &state).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(reply["result"]["content"][0]["text"], STOPPED);
    }
}
