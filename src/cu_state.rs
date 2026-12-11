// Computer use: what the computer-use server (computer.rs) and its on-screen overlay (cu_overlay.rs) share.
// One process does both: `drift.exe --computer-use-mcp --agent <name>` is started by Claude Code as an MCP
// server for a chat that has computer use on. The server thread acts (mouse, keyboard, screenshots) and
// writes here; the overlay window (edge lights, the agent's cursor, the "using your computer" pill) reads.
// Coordinates are physical screen pixels on the virtual desktop (what SetCursorPos uses).
use std::sync::{Arc, Mutex};

/// The kind of the latest action (the overlay labels and animates it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CuAction {
    Idle,
    Screenshot,
    Move,
    Click,
    DoubleClick,
    RightClick,
    Drag,
    Type,
    Key,
    Scroll,
    Wait,
}

#[derive(Clone, Debug)]
pub struct CuState {
    /// The chat's name, shown in the pill ("thinke is using your computer").
    pub agent: String,
    /// Set by the first action: the overlay appears then (a chat that never acts shows nothing).
    pub active: bool,
    /// Where the agent's cursor goes next (physical px, virtual desktop). None until the first pointer action.
    pub cursor: Option<(f32, f32)>,
    pub action: CuAction,
    /// A short plain label for the pill: "Clicking", "Typing", "Looking at the screen"...
    pub label: String,
    /// When the latest action happened (crate::model::now_secs()). The lights fade after a few idle seconds.
    pub last_at: f64,
    /// Goes up by one per click, so the overlay draws one ripple per click.
    pub clicks: u64,
    /// The person pressed Esc: every later action is refused, and the overlay says it stopped.
    pub stopped: bool,
    /// The server's input closed (Claude's turn ended): the overlay fades out and the process exits.
    pub done: bool,
}

pub type Shared = Arc<Mutex<CuState>>;

pub fn new_shared(agent: &str) -> Shared {
    Arc::new(Mutex::new(CuState {
        agent: agent.to_string(),
        active: false,
        cursor: None,
        action: CuAction::Idle,
        label: String::new(),
        last_at: 0.0,
        clicks: 0,
        stopped: false,
        done: false,
    }))
}
