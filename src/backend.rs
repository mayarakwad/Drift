// Talking to the AIs. Each chat gets its own worker thread; ACP agents and Antigravity keep one process
// (and session) alive per chat, the others start a process (or a web request) per message.
use crate::providers::{self, Engine, ProviderCfg};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Event {
    /// The answer so far (live output).
    Partial { node: u64, text: String },
    Done { node: u64, text: String, session: Option<String> },
    Failed { node: u64, error: String },
    /// The agent asks before doing something: (option id, label) pairs; reply with an id or None (deny).
    Permission { node: u64, title: String, options: Vec<(String, String)>, reply: Sender<Option<String>> },
    /// A terminal card's output.
    Term { node: u64, text: String, done: bool },
}

#[derive(Clone)]
pub struct Ask {
    pub node: u64,
    pub provider: String,
    pub cfg: ProviderCfg,
    pub key: String,
    pub model: String,
    pub prompt: String,
    /// Earlier turns (user/assistant), for the APIs that are sent the whole conversation.
    pub history: Vec<(bool, String)>,
    pub session: Option<String>,
    /// Branch: start a new Claude session from this one.
    pub fork: bool,
    pub folder: PathBuf,
    pub allow_edits: bool,
    pub system_note: Option<String>,
    /// Computer use is on for this chat (it only takes effect with Claude: see `uses_computer`).
    pub computer_use: bool,
    /// The chat's title: the name the computer-use server shows on its glowing border.
    pub agent_name: String,
}

/// What a chat with computer use is told, put ahead of its prompt each time (a chat's CLAUDE.md is written once, so a line there would go stale).
pub const COMPUTER_USE_NOTE: &str = "You have computer-use tools (the drift-computer server: screenshot, left_click, double_click, right_click, move, drag, type, key, scroll, wait). Take a screenshot first; every coordinate is a pixel of the screenshot you were given. The person can press Esc to stop you.";

/// The name of the MCP server that acts on the computer.
const COMPUTER_SERVER: &str = "drift-computer";

/// Computer use is for Claude only: the other AIs have no way to be given the tools.
pub fn uses_computer(ask: &Ask) -> bool {
    ask.computer_use && providers::def(&ask.provider).engine == Engine::Claude
}

/// The MCP config that starts Drift itself as the computer-use server for the chat called `agent`.
pub fn computer_mcp_config(exe: &std::path::Path, agent: &str) -> String {
    json!({"mcpServers": {COMPUTER_SERVER: {"command": exe.to_string_lossy(), "args": ["--computer-use-mcp", "--agent", agent]}}}).to_string()
}

/// The arguments for one `claude -p` run, after the start command's own. `mcp_config` is the config file to load
/// when computer use is on. Kept apart from the process so a test can see what Claude would be given.
fn claude_args(mut args: Vec<String>, ask: &Ask, mcp_config: Option<&std::path::Path>) -> Vec<String> {
    args.extend(["-p", "--output-format", "json"].map(String::from));
    if let Some(s) = &ask.session {
        args.push("--resume".into());
        args.push(s.clone());
        if ask.fork {
            args.push("--fork-session".into());
        }
    }
    if !ask.model.trim().is_empty() {
        args.push("--model".into());
        args.push(ask.model.trim().into());
    }
    if ask.allow_edits {
        args.extend(["--permission-mode", "acceptEdits"].map(String::from));
    }
    // These two take lists, so they go last: nothing after them can be mistaken for one of their values.
    if let (true, Some(cfg)) = (uses_computer(ask), mcp_config) {
        args.push("--mcp-config".into());
        args.push(cfg.to_string_lossy().into_owned());
        args.push("--allowedTools".into());
        args.push(format!("mcp__{COMPUTER_SERVER}"));
    }
    args
}

pub struct Workers {
    map: HashMap<u64, Sender<Ask>>,
}

impl Default for Workers {
    fn default() -> Self {
        Workers { map: HashMap::new() }
    }
}

impl Workers {
    pub fn send(&mut self, ask: Ask, tx: Sender<Event>, ctx: egui::Context) {
        let node = ask.node;
        let ask = match self.map.get(&node) {
            Some(w) => match w.send(ask) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => ask,
        };
        let (wtx, wrx) = channel::<Ask>();
        let _ = wtx.send(ask);
        self.map.insert(node, wtx);
        std::thread::spawn(move || worker(wrx, tx, ctx));
    }
    /// Forget a chat's worker (its agent process ends with it).
    pub fn drop_chat(&mut self, node: u64) {
        self.map.remove(&node);
    }
}

/// A live agent process kept between messages.
struct Live {
    key: String,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    stderr: Arc<Mutex<String>>,
    session: String,
    next_id: u64,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn worker(rx: Receiver<Ask>, tx: Sender<Event>, ctx: egui::Context) {
    let mut live: Option<Live> = None;
    while let Ok(ask) = rx.recv() {
        let node = ask.node;
        let _ = std::fs::create_dir_all(&ask.folder);
        if let Some(note) = &ask.system_note {
            for f in ["CLAUDE.md", "AGENTS.md", "GEMINI.md"] {
                let p = ask.folder.join(f);
                if !p.exists() {
                    let _ = std::fs::write(&p, note);
                }
            }
        }
        let d = providers::def(&ask.provider);
        let result = match d.engine {
            Engine::Claude => run_claude(&ask),
            Engine::Codex => run_codex(&ask),
            Engine::OpenAi => run_openai(&ask),
            Engine::Ollama => run_ollama(&ask),
            Engine::Acp => run_acp(&ask, &mut live, &tx, &ctx),
            Engine::Agy => run_agy(&ask, &mut live, &tx, &ctx),
        };
        let ev = match result {
            Ok((text, session)) => Event::Done { node, text, session },
            Err(error) => Event::Failed { node, error },
        };
        let _ = tx.send(ev);
        ctx.request_repaint();
    }
}

fn missing(d: &providers::ProviderDef, program: &str) -> String {
    format!("{} isn't installed on this computer (couldn't find `{program}`). {} You can also set its start command in Settings > AI.", d.name, d.get_it)
}

fn program_for(ask: &Ask) -> Result<(PathBuf, Vec<String>), String> {
    let d = providers::def(&ask.provider);
    let (p, args) = providers::start_command(d, &ask.cfg).ok_or_else(|| format!("{}: set its start command in Settings > AI.", d.name))?;
    let path = providers::find_program(&p).ok_or_else(|| missing(d, &p))?;
    Ok((path, args))
}

fn spawn_err(d: &providers::ProviderDef, e: std::io::Error) -> String {
    format!("Couldn't start {}: {e}", d.name)
}

fn last_json_lines(out: &str) -> Vec<Value> {
    out.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).collect()
}

fn short(s: &str) -> String {
    let t = s.trim();
    if t.chars().count() > 700 { t.chars().rev().take(700).collect::<Vec<_>>().into_iter().rev().collect() } else { t.to_string() }
}

// ---------- Claude Code: claude -p --output-format json

fn run_claude(ask: &Ask) -> Result<(String, Option<String>), String> {
    let d = providers::def("claude");
    let (path, args) = program_for(ask)?;
    // Computer use: a small MCP config in the temp folder (not the chat's folder, which can be the person's project)
    // that starts this very program as the server. It is written again each run, so a moved exe is picked up.
    let mcp_config = if uses_computer(ask) {
        let exe = std::env::current_exe().map_err(|e| format!("Couldn't find Drift's own program for computer use: {e}"))?;
        let file = std::env::temp_dir().join(format!("drift-computer-{}.mcp.json", ask.node));
        std::fs::write(&file, computer_mcp_config(&exe, &ask.agent_name)).map_err(|e| format!("Couldn't write the computer-use settings: {e}"))?;
        Some(file)
    } else {
        None
    };
    let args = claude_args(args, ask, mcp_config.as_deref());
    let mut cmd = providers::command(&path, &args);
    cmd.current_dir(&ask.folder).env_remove("CLAUDECODE").env_remove("CLAUDE_CODE_ENTRYPOINT");
    let prompt = if mcp_config.is_some() { format!("[{COMPUTER_USE_NOTE}]\n\n{}", ask.prompt) } else { ask.prompt.clone() };
    let out = one_shot(cmd, &prompt).map_err(|e| spawn_err(d, e))?;
    let v = last_json_lines(&out.0).into_iter().rev().find(|v| v.get("result").is_some() || v.get("is_error").is_some());
    match v {
        Some(v) => {
            let text = v.get("result").and_then(|r| r.as_str()).unwrap_or("").to_string();
            let session = v.get("session_id").and_then(|s| s.as_str()).map(String::from);
            if v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false) {
                Err(if text.is_empty() { "Claude Code reported an error.".into() } else { text })
            } else {
                Ok((if text.is_empty() { "(no answer)".into() } else { text }, session))
            }
        }
        None => Err(fallback_error(d.name, &out)),
    }
}

// ---------- Codex: codex exec --json [resume <id>] -

fn run_codex(ask: &Ask) -> Result<(String, Option<String>), String> {
    let d = providers::def("codex");
    let (path, mut args) = program_for(ask)?;
    args.extend(["exec", "--json", "--skip-git-repo-check"].map(String::from));
    if !ask.model.trim().is_empty() {
        args.push("-m".into());
        args.push(ask.model.trim().into());
    }
    if ask.allow_edits {
        args.push("--full-auto".into());
    } else {
        args.extend(["-s", "read-only"].map(String::from));
    }
    if let Some(s) = &ask.session {
        args.push("resume".into());
        args.push(s.clone());
    }
    args.push("-".into()); // the prompt comes on stdin
    let mut cmd = providers::command(&path, &args);
    cmd.current_dir(&ask.folder);
    let out = one_shot(cmd, &ask.prompt).map_err(|e| spawn_err(d, e))?;
    let mut session = ask.session.clone();
    let mut texts = vec![];
    let mut error = None;
    for v in last_json_lines(&out.0) {
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if let Some(id) = v.get("thread_id").or_else(|| v.get("session_id")).and_then(|s| s.as_str()) {
            session = Some(id.to_string());
        }
        if let Some(item) = v.get("item") {
            if item.get("type").and_then(|t| t.as_str()) == Some("agent_message") {
                if let Some(t) = item.get("text").and_then(|t| t.as_str()) {
                    texts.push(t.to_string());
                }
            }
        }
        // Older event shape: {"msg": {"type": "agent_message", "message": ...}}
        if let Some(msg) = v.get("msg") {
            match msg.get("type").and_then(|t| t.as_str()) {
                Some("agent_message") => {
                    if let Some(t) = msg.get("message").and_then(|t| t.as_str()) {
                        texts.push(t.to_string());
                    }
                }
                Some("session_configured") => {
                    if let Some(id) = msg.get("session_id").and_then(|s| s.as_str()) {
                        session = Some(id.to_string());
                    }
                }
                Some("error") => error = msg.get("message").and_then(|t| t.as_str()).map(String::from),
                _ => {}
            }
        }
        if ty == "error" || ty == "turn.failed" {
            error = v.get("message").or_else(|| v.pointer("/error/message")).and_then(|t| t.as_str()).map(String::from).or(error);
        }
    }
    if !texts.is_empty() {
        Ok((texts.join("\n\n"), session))
    } else if let Some(e) = error {
        Err(e)
    } else {
        Err(fallback_error(d.name, &out))
    }
}

fn fallback_error(name: &str, out: &(String, String)) -> String {
    let msg = if out.1.trim().is_empty() { short(&out.0) } else { short(&out.1) };
    if msg.is_empty() { format!("{name} gave no answer.") } else { msg }
}

/// Run a process, give it the prompt on stdin, wait for it, return (stdout, stderr).
fn one_shot(mut cmd: std::process::Command, input: &str) -> std::io::Result<(String, String)> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut s) = child.stdin.take() {
        let _ = s.write_all(input.as_bytes());
    }
    let out = child.wait_with_output()?;
    Ok((String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

// ---------- web APIs through curl (built into Windows 10 and later)

fn post_json(url: &str, headers: &[(String, String)], body: &Value, tag: u64) -> Result<Value, String> {
    let dir = std::env::temp_dir();
    let stamp = format!("{}-{}", tag, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let body_f = dir.join(format!("drift-body-{stamp}.json"));
    let head_f = dir.join(format!("drift-head-{stamp}.txt"));
    std::fs::write(&body_f, body.to_string()).map_err(|e| e.to_string())?;
    let mut h = String::from("Content-Type: application/json\n");
    for (k, v) in headers {
        h.push_str(&format!("{k}: {v}\n"));
    }
    std::fs::write(&head_f, h).map_err(|e| e.to_string())?;
    let curl = providers::find_program("curl").unwrap_or_else(|| PathBuf::from("curl"));
    let args: Vec<String> = vec![
        "-sS".into(),
        "--max-time".into(),
        "600".into(),
        "-X".into(),
        "POST".into(),
        url.into(),
        "-H".into(),
        format!("@{}", head_f.display()),
        "--data-binary".into(),
        format!("@{}", body_f.display()),
    ];
    let res = one_shot(providers::command(&curl, &args), "");
    let _ = std::fs::remove_file(&body_f);
    let _ = std::fs::remove_file(&head_f);
    let (out, err) = res.map_err(|e| format!("Couldn't reach {url}: {e}"))?;
    if out.trim().is_empty() {
        return Err(if err.trim().is_empty() { format!("No answer from {url}") } else { short(&err) });
    }
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| short(&out))?;
    if let Some(e) = v.get("error") {
        let m = e.get("message").and_then(|m| m.as_str()).map(String::from).unwrap_or_else(|| e.to_string());
        return Err(m);
    }
    Ok(v)
}

fn messages(ask: &Ask) -> Vec<Value> {
    let mut m = vec![];
    if let Some(n) = &ask.system_note {
        m.push(json!({"role": "system", "content": n}));
    }
    for (user, text) in &ask.history {
        m.push(json!({"role": if *user { "user" } else { "assistant" }, "content": text}));
    }
    m.push(json!({"role": "user", "content": ask.prompt}));
    m
}

fn run_openai(ask: &Ask) -> Result<(String, Option<String>), String> {
    let d = providers::def(&ask.provider);
    let base = if ask.cfg.base_url.trim().is_empty() { d.base_url.to_string() } else { ask.cfg.base_url.trim().to_string() };
    if base.is_empty() {
        return Err(format!("{}: set its base URL in Settings > AI.", d.name));
    }
    if d.needs_key && ask.key.trim().is_empty() {
        return Err(format!("{} needs a key. {}", d.name, d.get_it));
    }
    let model = if !ask.model.trim().is_empty() { ask.model.trim().to_string() } else if !ask.cfg.model.trim().is_empty() { ask.cfg.model.trim().to_string() } else { d.default_model.to_string() };
    if model.is_empty() {
        return Err(format!("{}: set a model in Settings > AI.", d.name));
    }
    let mut headers = vec![];
    if !ask.key.trim().is_empty() {
        headers.push(("Authorization".to_string(), format!("Bearer {}", ask.key.trim())));
    }
    if d.id == "openrouter" {
        headers.push(("X-Title".to_string(), "Drift".to_string()));
    }
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let v = post_json(&url, &headers, &json!({"model": model, "messages": messages(ask)}), ask.node)?;
    let text = v.pointer("/choices/0/message/content").and_then(|c| c.as_str()).unwrap_or("").to_string();
    if text.is_empty() { Err(format!("{} gave no answer.", d.name)) } else { Ok((text, None)) }
}

fn run_ollama(ask: &Ask) -> Result<(String, Option<String>), String> {
    let d = providers::def("ollama");
    let base = if ask.cfg.base_url.trim().is_empty() { d.base_url.to_string() } else { ask.cfg.base_url.trim().to_string() };
    let model = if !ask.model.trim().is_empty() { ask.model.trim().to_string() } else if !ask.cfg.model.trim().is_empty() { ask.cfg.model.trim().to_string() } else { d.default_model.to_string() };
    let url = format!("{}/api/chat", base.trim_end_matches('/'));
    let v = post_json(&url, &[], &json!({"model": model, "messages": messages(ask), "stream": false}), ask.node)
        .map_err(|e| format!("Ollama: {e} (is Ollama running, with `{model}` pulled?)"))?;
    let text = v.pointer("/message/content").and_then(|c| c.as_str()).unwrap_or("").to_string();
    if text.is_empty() { Err("Ollama gave no answer.".into()) } else { Ok((text, None)) }
}

// ---------- live processes (ACP agents, Antigravity)

fn start_live(ask: &Ask, path: &PathBuf, args: &[String], key: String) -> Result<Live, String> {
    let d = providers::def(&ask.provider);
    let mut cmd = providers::command(path, args);
    cmd.current_dir(&ask.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| spawn_err(d, e))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr_pipe = child.stderr.take();
    let (ltx, lrx) = channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    if ltx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let stderr = Arc::new(Mutex::new(String::new()));
    if let Some(e) = stderr_pipe {
        let keep = stderr.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                if let Ok(mut s) = keep.lock() {
                    s.push_str(&line);
                    s.push('\n');
                    let n = s.len();
                    if n > 4000 {
                        *s = s[n - 4000..].to_string();
                    }
                }
            }
        });
    }
    Ok(Live { key, child, stdin, lines: lrx, stderr, session: String::new(), next_id: 1 })
}

fn write_line(live: &mut Live, v: &Value) -> Result<(), String> {
    let mut s = v.to_string();
    s.push('\n');
    live.stdin.write_all(s.as_bytes()).and_then(|_| live.stdin.flush()).map_err(|e| format!("The agent stopped: {e}"))
}

/// The next line, or an error once the process has ended.
fn next_line(live: &mut Live, name: &str) -> Result<String, String> {
    loop {
        match live.lines.recv_timeout(Duration::from_millis(500)) {
            Ok(l) => return Ok(l),
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(Some(_)) = live.child.try_wait() {
                    // Drain what's left before giving up.
                    if let Ok(l) = live.lines.try_recv() {
                        return Ok(l);
                    }
                    let err = live.stderr.lock().map(|s| short(&s)).unwrap_or_default();
                    return Err(if err.is_empty() { format!("{name} stopped.") } else { format!("{name} stopped: {err}") });
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(200));
                let err = live.stderr.lock().map(|s| short(&s)).unwrap_or_default();
                return Err(if err.is_empty() { format!("{name} stopped.") } else { format!("{name} stopped: {err}") });
            }
        }
    }
}

/// Send a JSON-RPC request and wait for its answer, handling what the agent says meanwhile.
fn acp_call(live: &mut Live, method: &str, params: Value, ask: &Ask, tx: &Sender<Event>, ctx: &egui::Context, text: &mut String) -> Result<Value, String> {
    let name = providers::def(&ask.provider).name;
    let id = live.next_id;
    live.next_id += 1;
    write_line(live, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
    loop {
        let line = next_line(live, name)?;
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        let m = v.get("method").and_then(|m| m.as_str());
        match m {
            None => {
                if v.get("id").and_then(|i| i.as_u64()) == Some(id) {
                    if let Some(e) = v.get("error") {
                        let msg = e.get("message").and_then(|m| m.as_str()).unwrap_or("error");
                        let data = e.get("data").map(|d| format!(" ({d})")).unwrap_or_default();
                        return Err(format!("{name}: {msg}{data}"));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
            Some("session/update") => {
                let up = v.pointer("/params/update").cloned().unwrap_or(Value::Null);
                match up.get("sessionUpdate").and_then(|s| s.as_str()) {
                    Some("agent_message_chunk") => {
                        if let Some(t) = up.pointer("/content/text").and_then(|t| t.as_str()) {
                            text.push_str(t);
                            let _ = tx.send(Event::Partial { node: ask.node, text: text.clone() });
                            ctx.request_repaint();
                        }
                    }
                    Some("tool_call") => {
                        if let Some(t) = up.get("title").and_then(|t| t.as_str()) {
                            let _ = tx.send(Event::Partial { node: ask.node, text: format!("{text}\n\n· {t}") });
                            ctx.request_repaint();
                        }
                    }
                    _ => {}
                }
            }
            Some("session/request_permission") => {
                let rid = v.get("id").cloned().unwrap_or(Value::Null);
                let title = v.pointer("/params/toolCall/title").and_then(|t| t.as_str()).unwrap_or("The agent wants to do something").to_string();
                let options: Vec<(String, String)> = v
                    .pointer("/params/options")
                    .and_then(|o| o.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|o| Some((o.get("optionId")?.as_str()?.to_string(), o.get("name").and_then(|n| n.as_str()).unwrap_or("Allow").to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                let (rtx, rrx) = channel();
                let _ = tx.send(Event::Permission { node: ask.node, title, options, reply: rtx });
                ctx.request_repaint();
                let pick = rrx.recv().unwrap_or(None);
                let outcome = match pick {
                    Some(o) => json!({"outcome": "selected", "optionId": o}),
                    None => json!({"outcome": "cancelled"}),
                };
                write_line(live, &json!({"jsonrpc": "2.0", "id": rid, "result": {"outcome": outcome}}))?;
            }
            Some(_) => {
                // Files and terminals weren't offered (clientCapabilities): say so to any request.
                if let Some(rid) = v.get("id") {
                    write_line(live, &json!({"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "Not supported by Drift"}}))?;
                }
            }
        }
    }
}

fn run_acp(ask: &Ask, live: &mut Option<Live>, tx: &Sender<Event>, ctx: &egui::Context) -> Result<(String, Option<String>), String> {
    let (path, args) = program_for(ask)?;
    let key = format!("acp|{}|{}", path.display(), args.join(" "));
    let restart = match live.as_mut() {
        Some(l) => l.key != key || matches!(l.child.try_wait(), Ok(Some(_))),
        None => true,
    };
    if restart {
        *live = None;
        let mut l = start_live(ask, &path, &args, key)?;
        let mut scratch = String::new();
        acp_call(
            &mut l,
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false}, "clientInfo": {"name": "Drift", "version": "0.1.0"}}),
            ask,
            tx,
            ctx,
            &mut scratch,
        )?;
        let folder = std::fs::canonicalize(&ask.folder).unwrap_or(ask.folder.clone());
        let mut cwd = folder.display().to_string();
        if let Some(stripped) = cwd.strip_prefix(r"\\?\") {
            cwd = stripped.to_string();
        }
        let r = acp_call(&mut l, "session/new", json!({"cwd": cwd, "mcpServers": []}), ask, tx, ctx, &mut scratch).map_err(|e| {
            if e.to_lowercase().contains("auth") {
                let d = providers::def(&ask.provider);
                format!("{e}. Sign in first: {}", d.get_it)
            } else {
                e
            }
        })?;
        l.session = r.get("sessionId").and_then(|s| s.as_str()).unwrap_or("").to_string();
        if l.session.is_empty() {
            return Err("The agent didn't start a session.".into());
        }
        *live = Some(l);
    }
    let l = live.as_mut().unwrap();
    let mut text = String::new();
    let session = l.session.clone();
    let r = acp_call(l, "session/prompt", json!({"sessionId": session, "prompt": [{"type": "text", "text": ask.prompt}]}), ask, tx, ctx, &mut text);
    match r {
        Ok(res) => {
            let stop = res.get("stopReason").and_then(|s| s.as_str()).unwrap_or("end_turn");
            if text.trim().is_empty() {
                Ok((if stop == "refusal" { "(the agent declined)".into() } else { "(no answer)".into() }, Some(session)))
            } else {
                Ok((text, Some(session)))
            }
        }
        Err(e) => {
            *live = None;
            Err(e)
        }
    }
}

// ---------- Antigravity: stream-json in and out

fn run_agy(ask: &Ask, live: &mut Option<Live>, tx: &Sender<Event>, ctx: &egui::Context) -> Result<(String, Option<String>), String> {
    let (path, mut args) = program_for(ask)?;
    args.extend(["--input-format", "stream-json", "--output-format", "stream-json"].map(String::from));
    if let Some(s) = &ask.session {
        let safe: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(80).collect();
        if !safe.is_empty() {
            args.push("--conversation".into());
            args.push(safe);
        }
    }
    if !ask.model.trim().is_empty() {
        args.push("--model".into());
        args.push(ask.model.trim().into());
    }
    if ask.allow_edits {
        args.extend(["--mode", "accept-edits"].map(String::from));
    }
    let key = format!("agy|{}|{}", path.display(), ask.model);
    let restart = match live.as_mut() {
        Some(l) => l.key != key || matches!(l.child.try_wait(), Ok(Some(_))),
        None => true,
    };
    if restart {
        *live = None;
        *live = Some(start_live(ask, &path, &args, key)?);
    }
    let l = live.as_mut().unwrap();
    if let Err(e) = write_line(l, &json!({"event": "user", "message": {"content": ask.prompt}})) {
        *live = None;
        return Err(e);
    }
    let mut steps: std::collections::BTreeMap<i64, String> = Default::default();
    let mut conversation = ask.session.clone();
    let mut error = None;
    loop {
        let line = match next_line(l, "Antigravity") {
            Ok(x) => x,
            Err(e) => {
                *live = None;
                return Err(e);
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        match v.get("event").and_then(|e| e.as_str()) {
            Some("init") => {
                if let Some(c) = v.get("conversation_id").or_else(|| v.pointer("/init/conversation_id")).and_then(|c| c.as_str()) {
                    conversation = Some(c.to_string());
                }
            }
            Some("step_update") => {
                let s = v.get("step_update").cloned().unwrap_or(Value::Null);
                if let Some(c) = s.get("conversation_id").and_then(|c| c.as_str()) {
                    conversation = Some(c.to_string());
                }
                match s.get("step_type").and_then(|t| t.as_str()) {
                    Some("agent_response") => {
                        let i = s.get("step_index").and_then(|n| n.as_i64()).unwrap_or(0);
                        let delta = s.get("text_delta").and_then(|t| t.as_str()).unwrap_or("");
                        let done = s.get("state").and_then(|t| t.as_str()) == Some("DONE");
                        let had = steps.entry(i).or_default();
                        // A DONE step may resend the whole text: keep only what's new.
                        let add = if done && delta.starts_with(had.as_str()) { delta[had.len()..].to_string() } else if done && had.ends_with(delta) { String::new() } else { delta.to_string() };
                        had.push_str(&add);
                        let text: Vec<&str> = steps.values().map(|s| s.as_str()).collect();
                        let _ = tx.send(Event::Partial { node: ask.node, text: text.join("\n\n") });
                        ctx.request_repaint();
                    }
                    Some("error_message") => {
                        error = s.get("text").or_else(|| s.get("message")).or_else(|| s.get("error")).map(|e| e.as_str().map(String::from).unwrap_or_else(|| e.to_string()));
                    }
                    _ => {}
                }
            }
            Some("result") => break,
            _ => {}
        }
    }
    let text: Vec<String> = steps.into_values().filter(|s| !s.trim().is_empty()).collect();
    if text.is_empty() {
        Err(error.unwrap_or_else(|| "Antigravity gave no answer.".into()))
    } else {
        Ok((text.join("\n\n"), conversation))
    }
}

// ---------- terminal cards: run one command, stream its output

pub fn run_terminal(node: u64, command: String, cwd: PathBuf, tx: Sender<Event>, ctx: egui::Context) {
    std::thread::spawn(move || {
        // CreateProcessW gets the folder as given and fails with
        // "Cannot create process" when it isn't one; it never makes the folder.
        if !cwd.is_dir() {
            let _ = tx.send(Event::Term { node, text: format!("Cannot create process: the folder {} doesn't exist\n", cwd.display()), done: true });
            ctx.request_repaint();
            return;
        }
        #[cfg(windows)]
        let mut cmd = {
            use std::os::windows::process::CommandExt;
            // The shell: ComSpec, else cmd.exe, found on PATH when relative and
            // refused unless it is a file (PathIsRelativeW, PATH
            // search, GetFileAttributesW must not be a folder).
            let shell = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into());
            let found = if std::path::Path::new(&shell).is_absolute() { Some(PathBuf::from(&shell)) } else { providers::find_program(&shell) };
            let Some(shell) = found.filter(|p| p.is_file()) else {
                let _ = tx.send(Event::Term { node, text: format!("Cannot create process: {shell} not found\n"), done: true });
                ctx.request_repaint();
                return;
            };
            let mut c = std::process::Command::new(shell);
            c.raw_arg(format!("/d /s /c \"{command}\""));
            c.creation_flags(0x0800_0000);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = std::process::Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        cmd.current_dir(&cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        match cmd.spawn() {
            Err(e) => {
                let _ = tx.send(Event::Term { node, text: format!("couldn't start: {e}\n"), done: true });
            }
            Ok(mut child) => {
                let err = child.stderr.take();
                let tx2 = tx.clone();
                let ctx2 = ctx.clone();
                let errt = std::thread::spawn(move || {
                    if let Some(e) = err {
                        for l in BufReader::new(e).lines().map_while(Result::ok) {
                            let _ = tx2.send(Event::Term { node, text: format!("{l}\n"), done: false });
                            ctx2.request_repaint();
                        }
                    }
                });
                if let Some(o) = child.stdout.take() {
                    for l in BufReader::new(o).lines().map_while(Result::ok) {
                        let _ = tx.send(Event::Term { node, text: format!("{l}\n"), done: false });
                        ctx.request_repaint();
                    }
                }
                let _ = errt.join();
                let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
                let tail = if code == 0 { String::new() } else { format!("(exit code {code})\n") };
                let _ = tx.send(Event::Term { node, text: tail, done: true });
            }
        }
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn ask(provider: &str, computer_use: bool) -> Ask {
        Ask {
            node: 1,
            provider: provider.into(),
            cfg: ProviderCfg::default(),
            key: String::new(),
            model: String::new(),
            prompt: "hi".into(),
            history: vec![],
            session: None,
            fork: false,
            folder: PathBuf::new(),
            allow_edits: false,
            system_note: None,
            computer_use,
            agent_name: "Helper".into(),
        }
    }

    #[test]
    fn computer_use_adds_the_mcp_arguments_only_when_on_and_only_for_claude() {
        let cfg = Path::new("C:/tmp/cu.json");
        let on = claude_args(vec![], &ask("claude", true), Some(cfg));
        let i = on.iter().position(|a| a == "--mcp-config").expect("--mcp-config is passed");
        assert_eq!(on[i + 1], "C:/tmp/cu.json");
        let j = on.iter().position(|a| a == "--allowedTools").expect("--allowedTools is passed");
        assert_eq!(on[j + 1], "mcp__drift-computer");
        assert!(on.contains(&"-p".to_string()), "the usual arguments stay");

        let off = claude_args(vec![], &ask("claude", false), Some(cfg));
        assert!(!off.iter().any(|a| a == "--mcp-config" || a == "--allowedTools"), "off: no tools");
        let none = claude_args(vec![], &ask("claude", true), None);
        assert!(!none.iter().any(|a| a == "--mcp-config"), "no config file: nothing to pass");
        for other in ["codex", "gemini", "antigravity"] {
            let a = claude_args(vec![], &ask(other, true), Some(cfg));
            assert!(!a.iter().any(|a| a == "--mcp-config" || a == "--allowedTools"), "{other} is not given the tools");
            assert!(!uses_computer(&ask(other, true)));
        }
        assert!(uses_computer(&ask("claude", true)));
        assert!(!uses_computer(&ask("claude", false)));
    }

    #[test]
    fn computer_use_keeps_the_other_arguments_in_place() {
        let mut a = ask("claude", true);
        a.session = Some("abc".into());
        a.fork = true;
        a.model = "opus".into();
        a.allow_edits = true;
        let args = claude_args(vec!["start".into()], &a, Some(Path::new("x.json")));
        assert_eq!(args[0], "start");
        let s = args.join(" ");
        assert!(s.contains("--resume abc --fork-session"));
        assert!(s.contains("--model opus"));
        assert!(s.contains("--permission-mode acceptEdits"));
        assert!(s.ends_with("--mcp-config x.json --allowedTools mcp__drift-computer"), "the lists go last: {s}");
    }

    #[test]
    fn the_mcp_config_starts_drift_as_the_computer_server() {
        let text = computer_mcp_config(Path::new("C:/Apps/Drift.exe"), "My \"agent\"");
        let v: Value = serde_json::from_str(&text).expect("valid JSON");
        let s = &v["mcpServers"]["drift-computer"];
        assert_eq!(s["command"], "C:/Apps/Drift.exe");
        assert_eq!(s["args"], json!(["--computer-use-mcp", "--agent", "My \"agent\""]));
    }
}
