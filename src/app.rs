// The window: sidebar, tab strip, the canvas and its cards, focus mode, search, settings.
use crate::backend::{self, Ask, Event, Workers};
use crate::providers::{self, PROVIDERS};
use std::collections::{BTreeMap, HashMap};
use crate::card::{self, Act, CardCtx};
use crate::focus;
use crate::icons::{self, Icon};
use crate::model::*;
use crate::theme::{hex, Accent, GridStyle, Palette, ThemeMode};
use egui::{
    emath::TSTransform, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Key, KeyboardShortcut, Layout,
    Modifiers, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

mod agents;
mod chrome;
mod flow;
mod task_ui;

use crate::talk;
use crate::tasks;

/// What a chat says when computer use is turned on for it.
const COMPUTER_USE_ON_NOTICE: &str = "Computer use is on: this agent can see your screen and use your mouse and keyboard. A glowing border shows while it works. Press Esc to stop it.";

/// A shared message on its way to a chat (see talk.rs): who said it, its number, its text, and how many
/// hand-off replies deep this chain is.
#[derive(Clone)]
struct Hand {
    to: u64,
    from: u64,
    mid: u64,
    text: String,
    hops: u32,
    /// A direct message (outside a group) brings its own prompt; a group hand-off builds it when it is sent.
    prompt: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    /// The home canvas (the first tab).
    Canvas,
    /// Another canvas, a tab of its own like a browser tab (its id in `Slot`).
    Board(u64),
    Card(u64),
    /// A blank "New tab" page (its own number) that offers New chat, New canvas, New focus and New note.
    /// Picking one replaces the tab with what it made. Not saved.
    New(u64),
}

/// What the "New tab" page can make.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NewTabKind {
    Chat,
    Canvas,
    Focus,
    Note,
}

/// A canvas that isn't on screen: its document, camera and file. The canvas on screen keeps its document in
/// `DriftApp::doc`; its slot's document is empty until it's left. Home is id 0.
pub struct Slot {
    id: u64,
    name: String,
    path: Option<PathBuf>,
    doc: Doc,
    cam: Camera,
    /// Whether it has a tab (a closed canvas keeps its file and can be opened again).
    open: bool,
}

/// One line of canvases/index.json.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct BoardEntry {
    id: u64,
    name: String,
    open: bool,
}

/// The canvases: home (slot 0) first, then the others from canvases/index.json, and the tabs that are open.
/// A screenshot run loads only home, and saves nothing.
fn load_boards(shot_mode: bool, home_path: &Option<PathBuf>) -> (Vec<Slot>, Vec<Tab>) {
    let home = Slot { id: 0, name: "Home".into(), path: home_path.clone(), doc: Doc::default(), cam: Camera::default(), open: true };
    let mut slots = vec![home];
    let mut tabs = vec![Tab::Canvas];
    if shot_mode {
        return (slots, tabs);
    }
    let index: Vec<BoardEntry> = std::fs::read_to_string(boards_dir().join("index.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    for e in index {
        let path = boards_dir().join(format!("{}.json", e.id));
        let doc = Doc::load_board(&path);
        let cam = doc.camera.unwrap_or_default();
        if e.open {
            tabs.push(Tab::Board(e.id));
        }
        slots.push(Slot { id: e.id, name: e.name, path: Some(path), doc, cam, open: e.open });
    }
    (slots, tabs)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SideView {
    Projects,
    Chats,
}

/// The big view on the right of the rail: the canvas (with its tabs), the Agents view, or Workflows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Canvas,
    Agents,
    Workflows,
}

enum Op {
    Deleted(Node),
    Created(Node),
    Moved { id: u64, from: Rect, to: Rect },
}

#[derive(Clone)]
enum PAction {
    Show(u64),
    NewCanvas,
    NewTab,
    OpenBoard(u64),
    ShowProject(String),
    NewChat,
    NewNote,
    NewProject,
    FocusSelected,
    FocusAll,
    LeaveFocus,
    Fit,
    Zoom100,
    ToggleSidebar,
    ToggleTheme,
    Settings,
    Restore(u64),
    Undo,
    NewChatWith(String),
    NewTerminal,
    NewWeb,
    AskSeveral,
    FocusView(FocusView),
    OpenSaved(usize),
    SaveFocus,
    Trio,
    ConnectSelected,
    StopTalking,
    Bg(Background),
    Skin(String),
    Cards(crate::theme::CardStyle),
    Mascot(MascotStyle),
    Setup(bool),
}

struct PaletteState {
    query: String,
    sel: usize,
    fresh: bool,
}

pub struct Shot {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
    /// When the --shot-at-ms card appeared (app time).
    pub t0: Option<f64>,
}

/// Screenshot-only looks from the command line (set in main.rs). They apply only to a `--screenshot` run,
/// in memory: that run has no path to the user's canvas file, so nothing they set is saved.
#[derive(Clone, Default)]
pub struct ShotOpts {
    /// "light" or "dark".
    pub theme: Option<String>,
    /// A skin's id (skins.rs), or "classic".
    pub skin: Option<String>,
    /// "solid", "glass" or "outline".
    pub cards: Option<String>,
    /// --shot-motion reduced.
    pub reduced: bool,
    /// The title of the card to select.
    pub select: Option<String>,
    /// Seeds a sample chat: a question, a reply with a code block, and a short follow-up.
    pub chat: bool,
    /// Captures this many ms after a new chat appears (for a frame mid-animation).
    pub at_ms: Option<u64>,
    /// Opens a demo view: "group", "agent", "editor", "project", "workflows" or "wfeditor" (agents.rs).
    pub view: Option<String>,
    /// Opens a new canvas tab with one chat on it (the canvas-tab check).
    pub new_canvas: bool,
}

pub static SHOT_OPTS: std::sync::OnceLock<ShotOpts> = std::sync::OnceLock::new();

pub struct DriftApp {
    doc: Doc,
    path: Option<PathBuf>,
    pal: Palette,
    cam: Camera,
    fly: Option<(Camera, Camera, f64)>,
    pending_fly: Option<Camera>,
    pending_fly_home: bool,
    stage: Rect,
    first: bool,
    tabs: Vec<Tab>,
    active: usize,
    side_view: SideView,
    palette: Option<PaletteState>,
    settings_open: bool,
    focus: Option<Vec<u64>>,
    selected: Vec<u64>,
    undo: Vec<Op>,
    redo: Vec<Op>,
    move_from: Option<(u64, Rect)>,
    renaming: Option<(u64, String)>,
    new_project: Option<String>,
    new_project_done: bool,
    ctx_new: Option<(Kind, Pos2)>,
    request_draft_focus: Option<u64>,
    raise: Option<u64>,
    held_reveal: Option<(u64, bool)>,
    screen_rects: Vec<(u64, Rect)>,
    canvas_only: bool,
    help_open: bool,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    workers: Workers,
    /// Where to send the answer to an agent's "may I?" (per chat).
    perm_replies: HashMap<u64, Sender<Option<String>>>,
    keys: BTreeMap<String, String>,
    /// "Ask several AIs": the prompt and the AIs picked.
    fanout: Option<(String, Vec<String>)>,
    focus_view: FocusView,
    focus_main: Option<u64>,
    strip_offset: f32,
    wall_open: Option<u64>,
    save_focus_name: Option<String>,
    status_cache: HashMap<String, Result<String, String>>,
    /// A connection being drawn from this chat's handle.
    linking: Option<u64>,
    /// Cards on their way out: (card, where it was on screen, when).
    leaving: Vec<(Node, Rect, f64)>,
    /// Where each card was drawn last frame (screen), and when a focus change started (its glide).
    shown: HashMap<u64, Rect>,
    focus_sig: String,
    transition: f64,
    palette_at: f64,
    /// Messages waiting for a busy chat to finish its answer.
    relay_queue: Vec<Hand>,
    /// Direct messages waiting for an answer: (the chat asked, the chat that asked it). Its answer goes back once.
    dm_asks: Vec<(u64, u64)>,
    /// Hand-offs on their way, for the connector's travelling light: (from, to, when).
    flights: Vec<(u64, u64, f64)>,
    /// This frame's time.
    now: f64,
    /// The look cross-fading: from, to, since.
    pal_from: Palette,
    pal_target: Palette,
    pal_at: f64,
    /// Clicks on the empty canvas (where, when) and connection sparks (where, when, colours).
    ripples: Vec<(Pos2, f64)>,
    sparks: Vec<(Pos2, f64, Color32, Color32)>,
    /// Branched Claude chats whose next message forks the session.
    branch_fork: std::collections::HashSet<u64>,
    dirty: bool,
    last_save: f64,
    frames: u64,
    shot: Option<Shot>,
    toast: Option<(String, f64)>,
    /// Chats that answered while you were elsewhere (the list panel's "Unread"): cleared when you open them. Not saved.
    unread: std::collections::HashSet<u64>,
    /// The chats list: which tab (0 All, 1 Unread) and the time the list was last (re)shown, for its staggered entrance.
    list_tab: usize,
    list_shown: f64,
    /// When the open tab last changed (for the crossfade between views).
    view_changed: f64,
    prev_view: Option<(Screen, Tab)>,
    /// Which big view is up (the canvas and its tabs, Agents, or Workflows).
    screen: Screen,
    /// The Agents view's own state (list tab, open conversation, editors).
    agents_ui: agents::AgentsUi,
    /// When each agent's current answer started (unix seconds), and how long the last one took.
    working_since: HashMap<u64, f64>,
    turn_secs: HashMap<u64, f32>,
    /// Workflow runs that are passing answers from one agent to the next.
    wf_runs: Vec<agents::WfRun>,
    /// The error of each workflow's last run that failed, shown on its row until it runs again.
    wf_errors: HashMap<u64, String>,
    /// Which canvas is on screen (its slot id: 0 is home). Its document is `doc`; the others are in `slots`.
    current: u64,
    slots: Vec<Slot>,
}

impl DriftApp {
    pub fn new(shot: Option<PathBuf>) -> Self {
        let shot_mode = shot.is_some();
        let path = if shot_mode { None } else { Some(data_dir().join("canvas.json")) };
        let doc = path.as_ref().map(Doc::load).unwrap_or_default();
        let (tx, rx) = channel();
        let pal = Palette::themed(doc.settings.theme, doc.settings.accent, &doc.settings.look.skin, doc.settings.look.card_style);
        let (slots, tabs) = load_boards(shot_mode, &path);
        DriftApp {
            cam: doc.camera.unwrap_or_default(),
            first: doc.camera.is_none(),
            doc,
            path,
            pal,
            fly: None,
            pending_fly: None,
            pending_fly_home: false,
            stage: Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 760.0)),
            tabs,
            current: 0,
            slots,
            active: 0,
            side_view: SideView::Projects,
            palette: None,
            settings_open: false,
            focus: None,
            selected: vec![],
            undo: vec![],
            redo: vec![],
            move_from: None,
            renaming: None,
            new_project: None,
            new_project_done: false,
            ctx_new: None,
            request_draft_focus: None,
            raise: None,
            held_reveal: None,
            screen_rects: vec![],
            canvas_only: false,
            help_open: false,
            tx,
            rx,
            workers: Workers::default(),
            perm_replies: HashMap::new(),
            keys: if shot_mode { BTreeMap::new() } else { load_keys() },
            fanout: None,
            focus_view: FocusView::Tiles,
            focus_main: None,
            strip_offset: 0.0,
            wall_open: None,
            save_focus_name: None,
            branch_fork: Default::default(),
            status_cache: HashMap::new(),
            linking: None,
            leaving: vec![],
            shown: HashMap::new(),
            focus_sig: String::new(),
            transition: 0.0,
            palette_at: 0.0,
            relay_queue: vec![],
            dm_asks: vec![],
            flights: vec![],
            now: 0.0,
            pal_from: pal,
            pal_target: pal,
            pal_at: 0.0,
            ripples: vec![],
            sparks: vec![],
            dirty: false,
            last_save: 0.0,
            frames: 0,
            shot: shot.map(|p| Shot { path: p, requested: false, done: Arc::new(AtomicBool::new(false)), t0: None }),
            toast: None,
            unread: Default::default(),
            list_tab: 0,
            list_shown: 0.0,
            view_changed: 0.0,
            prev_view: None,
            screen: Screen::Canvas,
            agents_ui: Default::default(),
            working_since: HashMap::new(),
            turn_secs: HashMap::new(),
            wf_runs: vec![],
            wf_errors: HashMap::new(),
        }
    }

    /// For checking the layout by hand: DRIFT_SHOT_FOCUS=1 opens in focus mode on every card.
    pub fn with_test_state(mut self) -> Self {
        if let Some(v) = std::env::var_os("DRIFT_SHOT_FOCUS") {
            self.focus = Some(self.doc.nodes.iter().map(|n| n.id).collect());
            self.selected = vec![2];
            self.focus_view = match v.to_string_lossy().as_ref() {
                "stage" => FocusView::Stage,
                "strip" => FocusView::Strip,
                "wall" => FocusView::Wall,
                _ => FocusView::Tiles,
            };
        }
        if std::env::var_os("DRIFT_SHOT_TRIO").is_some() {
            self.doc.settings.look.background = Background::Aurora;
            self.stage = Rect::from_min_size(pos2(chrome::RAIL_W + chrome::SIDEBAR_W, 38.0), vec2(1280.0 - chrome::RAIL_W - chrome::SIDEBAR_W, 762.0));
            self.add_talking_group(&["codex", "claude", "gemini"], pos2(768.0, 420.0));
            self.first = false;
            self.flights.push((self.doc.next_id - 2, self.doc.next_id - 1, 0.0));
        }
        if let Some(k) = std::env::var_os("DRIFT_SHOT_SKIN") {
            let look = &mut self.doc.settings.look;
            look.skin = k.to_string_lossy().to_string();
            look.card_style = crate::theme::CardStyle::Glass;
            look.background = Background::Constellation;
            look.mascot_style = MascotStyle::Holo;
            self.selected = vec![2];
            let s = &self.doc.settings;
            self.pal = Palette::themed(s.theme, s.accent, &s.look.skin, s.look.card_style);
            self.pal_target = self.pal;
        }
        if std::env::var_os("DRIFT_SHOT_PROVIDERS").is_some() {
            self.settings_open = true;
        }
        // The --shot-* looks (main.rs). In memory only: a screenshot run never saves the canvas.
        if let (Some(opts), true) = (SHOT_OPTS.get(), self.shot.is_some()) {
            let s = &mut self.doc.settings;
            if let Some(t) = &opts.theme {
                s.theme = if t == "light" { ThemeMode::Light } else { ThemeMode::Dark };
            }
            if let Some(k) = &opts.skin {
                s.look.skin = k.clone();
            }
            if let Some(c) = &opts.cards {
                s.look.card_style = match c.as_str() {
                    "glass" => crate::theme::CardStyle::Glass,
                    "outline" => crate::theme::CardStyle::Outline,
                    _ => crate::theme::CardStyle::Solid,
                };
            }
            if opts.reduced {
                s.look.reduced_motion = true;
            }
            let s = &self.doc.settings;
            self.pal = Palette::themed(s.theme, s.accent, &s.look.skin, s.look.card_style);
            self.pal_target = self.pal;
            if opts.chat {
                let target = self.doc.nodes.iter().position(|n| n.title == "Assistant").or_else(|| self.doc.nodes.iter().position(|n| n.kind == Kind::Chat));
                if let Some(i) = target {
                    let m = &mut self.doc.nodes[i].messages;
                    m.clear();
                    m.push(Message { group: 0, mid: 0, from: None, role: Role::User, text: "Show me a small Rust function that adds two numbers.".into() });
                    m.push(Message { group: 0, mid: 0,
                        from: None,
                        role: Role::Assistant,
                        text: "Here it is:\n\n```rust\nfn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n```\n\nIt returns the sum of the two numbers.".into(),
                    });
                    // A message another agent sent: its own box in its model's colour, "via Codex".
                    m.push(Message { group: 0, mid: 0, from: Some("Codex".into()), role: Role::User, text: "Hi! Can you add a test for it too? 👋".into() });
                    m.push(Message { group: 0, mid: 0, from: None, role: Role::Assistant, text: "Sure, adding a test now.".into() });
                }
            }
            if opts.new_canvas {
                self.new_canvas();
                self.add_node(Kind::Chat, None);
            }
            if let Some(title) = &opts.select {
                if let Some(n) = self.doc.nodes.iter().find(|n| &n.title == title) {
                    self.selected = vec![n.id];
                }
            }
            if let Some(view) = opts.view.as_deref().filter(|v| *v != "mascots") {
                self.seed_demo(view);
            }
        }
        self
    }

    /// The next card id any canvas may use, so a card id means one card across all canvases (chats answer
    /// by id, so two canvases must never share one).
    fn next_global_id(&self) -> u64 {
        self.slots.iter().map(|s| s.doc.next_id).chain(std::iter::once(self.doc.next_id)).max().unwrap_or(4)
    }

    /// Make canvas `to` the one on screen. Its document and camera come in; the one on screen goes back to
    /// its slot and is saved. The settings stay the user's: they come with the canvas that's on screen.
    fn switch_canvas(&mut self, to: u64) {
        if to == self.current {
            return;
        }
        let Some(to_i) = self.slots.iter().position(|s| s.id == to) else { return };
        let Some(from_i) = self.slots.iter().position(|s| s.id == self.current) else { return };
        let next = self.next_global_id();
        let settings = self.doc.settings.clone();
        self.doc.camera = Some(self.cam);
        let mut out = std::mem::take(&mut self.doc);
        if let Some(p) = &self.path {
            out.save(p);
        }
        self.slots[from_i].doc = out;
        self.slots[from_i].cam = self.cam;
        let mut incoming = std::mem::take(&mut self.slots[to_i].doc);
        incoming.settings = settings;
        incoming.next_id = incoming.next_id.max(next);
        self.doc = incoming;
        self.cam = self.slots[to_i].cam;
        self.path = self.slots[to_i].path.clone();
        self.current = to;
        self.first = false;
        self.dirty = true;
        // What was on the old canvas doesn't carry over.
        self.selected.clear();
        self.focus = None;
        self.undo.clear();
        self.redo.clear();
        self.renaming = None;
        self.linking = None;
        self.move_from = None;
        self.leaving.clear();
        self.shown.clear();
        self.fly = None;
        self.pending_fly = None;
        self.screen_rects.clear();
        self.held_reveal = None;
        self.raise = None;
        self.ripples.clear();
        self.sparks.clear();
        self.flights.clear();
    }

    /// Show the tab of the canvas on screen (home's tab, or that canvas's own tab), e.g. when a card is revealed.
    fn show_canvas_tab(&mut self) {
        let want = if self.current == 0 { Tab::Canvas } else { Tab::Board(self.current) };
        self.active = self.tabs.iter().position(|t| *t == want).unwrap_or(0);
    }

    /// The canvas a chat (or card) is on: the one on screen, or the slot that holds it.
    fn canvas_of_node(&self, node: u64) -> Option<u64> {
        if self.doc.node(node).is_some() {
            return Some(self.current);
        }
        self.slots.iter().find(|s| s.doc.node(node).is_some()).map(|s| s.id)
    }

    /// Save the list of canvases (canvases/index.json). A screenshot run saves nothing.
    fn save_boards(&self) {
        if self.path.is_none() {
            return;
        }
        let list: Vec<BoardEntry> = self.slots.iter().filter(|s| s.id != 0).map(|s| BoardEntry { id: s.id, name: s.name.clone(), open: s.open }).collect();
        let dir = boards_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(dir.join("index.json"), s);
        }
    }

    /// A new, empty canvas in a tab of its own, and it's on screen.
    fn new_canvas(&mut self) {
        let id = self.slots.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let n = self.slots.iter().filter(|s| s.id != 0).count() + 1;
        let mut doc = Doc::default();
        doc.nodes.clear();
        doc.links.clear();
        doc.next_id = self.next_global_id();
        let path = boards_dir().join(format!("{id}.json"));
        if self.path.is_some() {
            doc.save(&path);
        }
        // A run that saves nothing (a screenshot, a test) gets a canvas that saves nothing either.
        let persisted = self.path.is_some();
        self.slots.push(Slot { id, name: format!("Canvas {n}"), path: persisted.then_some(path), doc, cam: Camera::default(), open: true });
        self.tabs.push(Tab::Board(id));
        self.active = self.tabs.len() - 1;
        self.switch_canvas(id);
        self.save_boards();
    }

    /// A blank "New tab" at the end of the strip, and it's on screen.
    fn new_tab(&mut self) {
        let n = self.tabs.iter().filter_map(|t| if let Tab::New(n) = t { Some(*n) } else { None }).max().map_or(1, |m| m + 1);
        self.tabs.push(Tab::New(n));
        self.active = self.tabs.len() - 1;
    }

    /// The "New tab" on screen makes `what` and gives its place to it: a chat or a note opens as a tab of its own
    /// (a chat with the caret in its box), a canvas as a canvas tab, and a focus shows the cards of the canvas (a chat is
    /// made first when it is empty, so there is something to focus on). Does nothing when the tab on screen isn't a New tab.
    fn pick_new_tab(&mut self, what: NewTabKind) {
        let Some(at) = self.tabs.get(self.active).and_then(|t| matches!(t, Tab::New(_)).then_some(self.active)) else { return };
        self.tabs.remove(at);
        self.active = at.min(self.tabs.len().saturating_sub(1));
        // The made tab goes where the New tab was.
        let place = |app: &mut Self, t: Tab| {
            let at = at.min(app.tabs.len());
            app.tabs.insert(at, t);
            app.active = at;
        };
        match what {
            NewTabKind::Chat | NewTabKind::Note => {
                let id = self.add_node(if what == NewTabKind::Chat { Kind::Chat } else { Kind::Note }, None);
                self.tabs.retain(|t| *t != Tab::Card(id));
                place(self, Tab::Card(id));
            }
            NewTabKind::Canvas => {
                self.new_canvas();
                if let Some(t) = self.tabs.pop() {
                    place(self, t);
                }
            }
            NewTabKind::Focus => {
                if self.doc.nodes.is_empty() {
                    self.add_node(Kind::Chat, None);
                }
                let ids: Vec<u64> = self.doc.nodes.iter().map(|n| n.id).collect();
                self.start_focus(ids);
            }
        }
    }

    /// Open a canvas that was closed (from the list of canvases), in a tab, and bring it on screen.
    fn open_board(&mut self, id: u64) {
        if let Some(s) = self.slots.iter_mut().find(|s| s.id == id) {
            s.open = true;
        }
        if !self.tabs.contains(&Tab::Board(id)) {
            self.tabs.push(Tab::Board(id));
        }
        self.active = self.tabs.iter().position(|t| *t == Tab::Board(id)).unwrap_or(0);
        self.switch_canvas(id);
        self.save_boards();
    }

    /// Close a canvas's tab. Its file stays: it can be opened again. Closing the one on screen goes home,
    /// and the card tabs that were on it close with it.
    fn close_board(&mut self, id: u64) {
        if let Some(s) = self.slots.iter_mut().find(|s| s.id == id) {
            s.open = false;
        }
        self.tabs.retain(|t| *t != Tab::Board(id));
        if self.current == id {
            self.switch_canvas(0);
            self.tabs.retain(|t| !matches!(t, Tab::Card(c) if self.doc.node(*c).is_none()));
            self.active = self.tabs.iter().position(|t| *t == Tab::Canvas).unwrap_or(0);
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.save_boards();
    }

    fn toast(&mut self, s: impl Into<String>, now: f64) {
        self.toast = Some((s.into(), now));
    }

    // ---------- card operations ----------

    fn add_node(&mut self, kind: Kind, at_screen: Option<Pos2>) -> u64 {
        let p = self.doc.settings.default_provider.clone();
        self.add_node_with(kind, at_screen, &p)
    }

    fn add_node_with(&mut self, kind: Kind, at_screen: Option<Pos2>, provider: &str) -> u64 {
        let size = match kind {
            Kind::Chat => NEW_CHAT_SIZE,
            Kind::Terminal => vec2(520.0, 380.0),
            Kind::Web => vec2(360.0, 240.0),
            Kind::Note => NEW_NOTE_SIZE,
        };
        let centre = at_screen.unwrap_or(self.stage.center());
        let cpos = self.cam.to_canvas(self.stage, centre) - size / 2.0;
        let at = if at_screen.is_some() { cpos } else { self.doc.free_spot(cpos, size) };
        let id = self.doc.next_id;
        self.doc.next_id += 1;
        let n_same = self.doc.nodes.iter().filter(|n| n.kind == kind).count();
        let title = match kind {
            Kind::Chat => format!("New chat {}", n_same),
            Kind::Note => format!("Note {}", n_same + 1),
            Kind::Terminal => format!("Terminal {}", n_same + 1),
            Kind::Web => "Web page".to_string(),
        };
        let mut n = Node::new(id, kind, &title, at, size);
        n.provider = provider.to_string();
        n.born = self.now;
        self.undo.push(Op::Created(n.clone()));
        self.redo.clear();
        self.doc.nodes.push(n);
        self.selected = vec![id];
        self.dirty = true;
        self.show_canvas_tab();
        self.focus = None;
        self.raise = Some(id);
        if matches!(kind, Kind::Chat | Kind::Terminal) {
            self.request_draft_focus = Some(id);
        }
        id
    }

    /// Every agent's name and colour, for the cards: a message from another agent is drawn in its colour.
    fn mate_colors(&self) -> Vec<(String, egui::Color32)> {
        // Each chat's model colour: a message it sends to another chat is tinted with it.
        self.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| (n.title.clone(), card::model_color(n))).collect()
    }

    /// The ready-to-send pieces for one chat's next message. `skip` is the shared message being answered
    /// (its number): it is in the prompt, so the history leaves it out (0 = none).
    fn ask_for(&self, n: &Node, prompt: String, fork: bool, skip: u64) -> Ask {
        let cfg = self.doc.settings.providers.get(&n.provider).cloned().unwrap_or_default();
        let model = if n.model.trim().is_empty() { cfg.model.clone() } else { n.model.clone() };
        // A chat in a project works in the project's folder (a Claude session in its own folder).
        let project_dir = n.project.as_ref().and_then(|p| self.doc.projects.iter().find(|x| &x.name == p)).map(|p| p.folder.trim().to_string()).filter(|f| !f.is_empty());
        let folder = if n.id == MAIN_ID {
            chats_dir().join("assistant")
        } else if let Some(dir) = project_dir {
            PathBuf::from(dir)
        } else {
            chats_dir().join("chats").join(format!("chat-{}", n.id))
        };
        let mut note = if n.id == MAIN_ID {
            "You are the assistant inside Drift, a desktop canvas of chats and notes. The chat box is narrow, so keep lines short. Reply in the user's language.\n".to_string()
        } else {
            "You are one chat on the user's Drift canvas, with this folder as your workspace. Answer clearly.\n".to_string()
        };
        // Every agent knows the others on the canvas and how to reach them, grouped or not. It goes in the prompt,
        // not the note: a chat's CLAUDE.md is written once, so a note would stay stale for chats that already exist.
        let mut prompt = format!("{}\n{}", talk::roster_text(&self.doc, n.id), prompt);
        // A member of an agent group also gets how to work in it (tasks, questions), in every prompt for the same reason.
        if let Some(g) = self.doc.groups.iter().find(|g| g.members.contains(&n.id)) {
            let protocol = if g.lead == n.id { tasks::lead_protocol() } else { tasks::member_protocol() };
            prompt = format!("{protocol}\n\n{prompt}");
        }
        let group = talk::group_of(&self.doc, n.id);
        if group.len() > 1 {
            note.push_str(&self.group_note(&group, n.id));
        }
        let history = n
            .messages
            .iter()
            .filter(|m| m.role != Role::Notice && (skip == 0 || m.mid != skip))
            .map(|m| (m.role == Role::User, m.text.clone()))
            .collect();
        Ask {
            node: n.id,
            provider: n.provider.clone(),
            key: self.keys.get(&n.provider).cloned().unwrap_or_default(),
            cfg,
            model,
            prompt,
            history,
            session: n.session.clone(),
            fork,
            folder,
            allow_edits: self.doc.settings.allow_edits,
            system_note: Some(note),
            computer_use: n.computer_use,
            agent_name: n.title.clone(),
        }
    }

    /// Turns computer use on or off for one chat (Claude only). Turning it on says so in the chat, in plain words.
    pub(crate) fn set_computer_use(&mut self, id: u64, on: bool) {
        let Some(n) = self.doc.node_mut(id) else { return };
        if n.computer_use == on || (on && providers::def(&n.provider).engine != providers::Engine::Claude) {
            return;
        }
        n.computer_use = on;
        if on {
            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: COMPUTER_USE_ON_NOTICE.into() });
        } else {
            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: "Computer use is off.".into() });
        }
        self.dirty = true;
    }

    /// For a chat in a group: the group's names and the rules of a shared chat (the roster lists each member's role).
    fn group_note(&self, group: &[u64], me: u64) -> String {
        let names: Vec<String> = group.iter().filter(|id| **id != me).filter_map(|id| self.doc.node(*id)).map(|n| n.title.clone()).collect();
        let mut s = String::from(
            "You're one member of a shared chat. The user and every member see the whole shared chat; its recent part comes first in your prompt. Answer only your own part, and don't answer for the others. Don't look for other chats' files: what they say comes to you in the chat.\n",
        );
        s.push_str(&format!("Your group's other members: {}.\n", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
        for g in self.doc.groups.iter().filter(|g| g.members.contains(&me)) {
            if g.lead == me {
                s.push_str("You are the group's lead: you answer when nobody is named with @.\n");
            }
            if !g.instructions.trim().is_empty() {
                s.push_str(&format!("Instructions for the group {}: {}\n", g.name, g.instructions.trim()));
            }
        }
        s
    }

    /// What a chat in a group is asked: the group's shared messages up to `mid`, then who wrote to it.
    /// A chat on its own gets the text as it is.
    fn shared_prompt(&self, group: &[u64], mid: u64, speaker: &str, text: &str) -> String {
        if group.len() < 2 {
            return text.to_string();
        }
        let mut s = String::from("The shared chat so far (oldest first):\n\n");
        for (who, said) in talk::transcript(&self.doc, group, mid, talk::TRANSCRIPT_LAST) {
            s.push_str(&format!("{who}: {said}\n\n"));
        }
        let who = if speaker == talk::YOU { "The user".to_string() } else { speaker.to_string() };
        s.push_str(&format!("{who} wrote to you in that chat. Answer your part clearly."));
        s
    }

    /// "Ask several AIs": one chat for each AI picked, side by side,
    /// the same message sent to each, then a focus on all of them.
    fn fan_out(&mut self, prompt: String, picks: Vec<String>, ctx: &egui::Context, now: f64) {
        if prompt.trim().is_empty() || picks.is_empty() {
            return;
        }
        let gap = 40.0;
        let total = picks.len() as f32 * NEW_CHAT_SIZE.x + (picks.len() as f32 - 1.0) * gap;
        let start = self.cam.to_canvas(self.stage, self.stage.center()) - vec2(total / 2.0, NEW_CHAT_SIZE.y / 2.0);
        let start = self.doc.free_spot(start, vec2(total, NEW_CHAT_SIZE.y));
        let mut ids = vec![];
        for (i, p) in picks.iter().enumerate() {
            let id = self.doc.next_id;
            self.doc.next_id += 1;
            let mut n = Node::new(id, Kind::Chat, providers::def(p).name, start + vec2(i as f32 * (NEW_CHAT_SIZE.x + gap), 0.0), NEW_CHAT_SIZE);
            n.provider = p.clone();
            n.born = self.now + i as f64 * 0.06; // one after the other
            n.draft = prompt.clone();
            self.undo.push(Op::Created(n.clone()));
            self.doc.nodes.push(n);
            ids.push(id);
        }
        for id in &ids {
            self.send(*id, ctx, now);
            if let Some(n) = self.doc.node_mut(*id) {
                n.title = providers::def(&n.provider).name.to_string();
            }
        }
        self.selected = ids.clone();
        self.focus_view = FocusView::Tiles;
        self.start_focus(ids);
        self.dirty = true;
    }

    /// A new chat that starts from this one (a branch): same AI; Claude forks its session,
    /// the APIs get the conversation again, other agents start fresh with the conversation as a note.
    fn branch(&mut self, from: u64, ctx: &egui::Context, now: f64) {
        let Some(src) = self.doc.node(from).cloned() else { return };
        let id = self.doc.next_id;
        self.doc.next_id += 1;
        let at = self.doc.free_spot(pos2(src.x + src.w + 40.0, src.y), vec2(src.w, src.h));
        let mut n = Node::new(id, Kind::Chat, &format!("{} (branch)", src.title), at, vec2(src.w, src.h));
        n.provider = src.provider.clone();
        n.model = src.model.clone();
        n.zoom = src.zoom;
        n.project = src.project.clone();
        n.role = src.role.clone();
        // The copy's messages are its own history, not shared ones: they keep no number.
        n.messages = src.messages.iter().cloned().map(|mut m| { m.mid = 0; m }).collect();
        n.born = self.now;
        let engine = providers::def(&src.provider).engine;
        match engine {
            providers::Engine::Claude => {
                n.session = src.session.clone();
                n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: "Branched: the next message continues from here in a new conversation.".into() });
                self.branch_fork.insert(id);
            }
            providers::Engine::OpenAi | providers::Engine::Ollama => {
                n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: "Branched: this chat carries the conversation above.".into() });
            }
            _ => {
                n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: "Branched: this AI starts a fresh session, so it won't remember the part above.".into() });
            }
        }
        self.undo.push(Op::Created(n.clone()));
        self.doc.nodes.push(n);
        self.selected = vec![id];
        self.raise = Some(id);
        self.request_draft_focus = Some(id);
        self.dirty = true;
        let _ = (ctx, now);
    }

    fn delete_node(&mut self, id: u64, now: f64) {
        if let Some(i) = self.doc.nodes.iter().position(|n| n.id == id && !n.permanent) {
            let mut n = self.doc.nodes.remove(i);
            n.deleted_at = Some(now_secs());
            self.undo.push(Op::Deleted(n.clone()));
            self.redo.clear();
            self.doc.trash.push(n.clone());
            let look = &self.doc.settings.look;
            if look.moves(look.motion_menus) {
                if let Some(r) = self.shown.get(&id) {
                    self.leaving.push((n.clone(), *r, now));
                }
            }
            self.relay_queue.retain(|q| q.to != id);
            // The card's connections go with it (Ctrl+Z brings the card back, not its links).
            self.doc.drop_dead_links();
            self.selected.retain(|s| *s != id);
            self.tabs.retain(|t| *t != Tab::Card(id));
            self.active = self.active.min(self.tabs.len() - 1);
            if let Some(f) = &mut self.focus {
                f.retain(|s| *s != id);
            }
            self.dirty = true;
            self.toast(format!("Deleted “{}”. Ctrl+Z brings it back.", n.title), now);
        }
    }

    fn restore(&mut self, id: u64) {
        if let Some(i) = self.doc.trash.iter().position(|n| n.id == id) {
            let mut n = self.doc.trash.remove(i);
            n.deleted_at = None;
            self.doc.nodes.push(n);
            self.selected = vec![id];
            self.dirty = true;
            self.show_node(id);
        }
    }

    fn do_undo(&mut self, now: f64) {
        let Some(op) = self.undo.pop() else { return };
        match &op {
            Op::Deleted(n) => {
                self.doc.trash.retain(|t| t.id != n.id);
                let mut n = n.clone();
                n.deleted_at = None;
                self.doc.nodes.push(n);
                self.toast("Brought it back.", now);
            }
            Op::Created(n) => {
                self.doc.nodes.retain(|x| x.id != n.id);
                self.tabs.retain(|t| *t != Tab::Card(n.id));
                self.active = self.active.min(self.tabs.len() - 1);
            }
            Op::Moved { id, from, .. } => self.set_rect(*id, *from),
        }
        self.redo.push(op);
        self.dirty = true;
    }

    fn do_redo(&mut self) {
        let Some(op) = self.redo.pop() else { return };
        match &op {
            Op::Deleted(n) => {
                self.doc.nodes.retain(|x| x.id != n.id);
                self.doc.trash.push(n.clone());
            }
            Op::Created(n) => self.doc.nodes.push(n.clone()),
            Op::Moved { id, to, .. } => self.set_rect(*id, *to),
        }
        self.undo.push(op);
        self.dirty = true;
    }

    fn set_rect(&mut self, id: u64, r: Rect) {
        if let Some(n) = self.doc.node_mut(id) {
            n.x = r.min.x;
            n.y = r.min.y;
            n.w = r.width();
            n.h = r.height();
        }
    }

    /// A camera move. With the look's "flights" motion on it glides there (the glide curve over
    /// the slow duration, scaled up a little for long trips); with motion reduced it jumps.
    fn fly_to(&mut self, to: Camera, now: f64) {
        let look = &self.doc.settings.look;
        if look.moves(look.motion_flights) {
            self.fly = Some((self.cam, to, now));
        } else {
            self.cam = to;
            self.fly = None;
        }
        self.dirty = true;
    }

    /// Show a card: in a focus that holds it, it is
    /// picked there and the camera never moves; a focus that doesn't hold it keeps it until the focus
    /// closes. On the canvas it is centred at the current zoom (`keep`, Ctrl+K's pick) or at least 90%,
    /// selected, brought to the front, and a chat gets the caret in its box.
    fn show_node(&mut self, id: u64) {
        self.reveal(id, false);
    }

    fn reveal(&mut self, id: u64, keep: bool) {
        self.show_canvas_tab();
        if let Some(f) = &self.focus {
            if f.contains(&id) {
                self.selected = vec![id];
                if !keep {
                    self.request_draft_focus = Some(id);
                }
            } else {
                self.held_reveal = Some((id, keep));
            }
            return;
        }
        let Some(n) = self.doc.node(id) else { return };
        let s = if keep { self.cam.scale } else { self.cam.scale.max(REVEAL_MIN_SCALE) };
        let c = n.rect().center();
        self.pending_fly = Some(Camera { x: -c.x * s, y: -c.y * s, scale: clamp_scale(s) });
        self.selected = vec![id];
        self.raise = Some(id);
        if !keep && n.kind == Kind::Chat {
            self.request_draft_focus = Some(id);
        }
    }

    fn leave_focus(&mut self) {
        self.focus = None;
        self.wall_open = None;
        self.strip_offset = 0.0;
        if let Some((id, keep)) = self.held_reveal.take() {
            self.reveal(id, keep);
        }
    }

    /// A project's frame whole on the stage, its name row included, never past 100%
    /// (margin 64, scale held to 0.15..1).
    fn show_project(&mut self, name: &str) {
        let Some(r) = self.doc.project_rect(name) else { return };
        self.show_canvas_tab();
        if self.focus.is_some() {
            return; // none while a focus is up
        }
        let r = Rect::from_min_max(r.min - vec2(0.0, GROUP_HEAD), r.max);
        let m = PROJECT_SHOW_MARGIN;
        let s = ((self.stage.width() - m * 2.0) / r.width()).min((self.stage.height() - m * 2.0) / r.height()).min(1.0).max(MIN_SCALE);
        let c = r.center();
        self.pending_fly = Some(Camera { x: -c.x * s, y: -c.y * s, scale: s });
    }

    fn fit_all(&mut self) {
        if let Some(b) = self.doc.bounds(None) {
            self.pending_fly = Some(Camera::fit(b, self.stage, 0.85, 48.0));
        }
    }

    fn zoom_by(&mut self, k: f32) {
        let to = self.cam.zoom_at(self.stage, self.cam.scale * k, self.stage.center());
        self.pending_fly = Some(to);
    }

    fn open_tab(&mut self, id: u64) {
        if let Some(i) = self.tabs.iter().position(|t| *t == Tab::Card(id)) {
            self.active = i;
        } else {
            self.tabs.push(Tab::Card(id));
            self.active = self.tabs.len() - 1;
        }
    }

    fn start_focus(&mut self, ids: Vec<u64>) {
        let ids: Vec<u64> = ids.into_iter().filter(|i| self.doc.node(*i).is_some()).collect();
        if !ids.is_empty() {
            self.show_canvas_tab();
            self.focus = Some(ids);
        }
    }

    fn send(&mut self, id: u64, ctx: &egui::Context, now: f64) {
        let Some(n) = self.doc.node_mut(id) else { return };
        if n.state == RunState::Working {
            return;
        }
        let text = n.draft.trim().to_string();
        if text.is_empty() {
            return;
        }
        n.draft.clear();
        if let Some(c) = text.strip_prefix('/') {
            let word = c.split_whitespace().next().unwrap_or("").to_string();
            let mut copied = false;
            match word.as_str() {
                "clear" => {
                    n.messages.clear();
                    n.session = None;
                    n.state = RunState::Idle;
                    n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: "Cleared. The next message starts a fresh conversation.".into() });
                }
                "copy" => {
                    if let Some(m) = n.messages.iter().rev().find(|m| m.role == Role::Assistant) {
                        ctx.copy_text(m.text.clone());
                        copied = true;
                    }
                }
                "help" => n.messages.push(Message { group: 0, mid: 0,
                    from: None, role: Role::Notice,
                    text: "Commands: /clear starts over, /copy copies the last answer, /model <name> picks a model (empty for the default), /help shows this. Enter sends, Shift+Enter makes a new line. Switch the AI from the ... menu at the top right of this chat.".into(),
                }),
                "model" => {
                    let m = c.trim_start_matches("model").trim().to_string();
                    n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: if m.is_empty() { "Model: back to the AI's default.".into() } else { format!("Model: {m}") } });
                    n.model = m;
                }
                other => n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: format!("/{other} isn't in this version. Try /help.") }),
            }
            if copied {
                self.toast("Copied the last answer.", now);
            }
            self.dirty = true;
            return;
        }
        if n.id != MAIN_ID && n.messages.iter().all(|m| m.role != Role::User) && n.title.starts_with("New chat") {
            let t: Vec<&str> = text.split_whitespace().take(5).collect();
            let mut t = t.join(" ");
            if t.chars().count() > 32 {
                t = t.chars().take(32).collect::<String>() + "…";
            }
            n.title = t;
        }
        // Who it's for: the chats it names with @ in this group, or this chat alone.
        let targets = talk::route_user(&self.doc, id, &text);
        let fork = self.branch_fork.remove(&id);
        self.post(id, targets, text, fork, ctx);
        self.dirty = true;
    }

    /// A person's message to `targets` (from the chat `origin`): each gets it in its card, then answers.
    /// A chat that's busy gets it after its answer.
    fn post(&mut self, origin: u64, targets: Vec<u64>, text: String, fork: bool, ctx: &egui::Context) {
        let mid = self.doc.next_id;
        self.doc.next_id += 1;
        for to in targets {
            let key = talk::group_key(&self.doc, to);
            let Some(n) = self.doc.node_mut(to) else { continue };
            n.messages.push(Message { group: key, mid, from: Some(talk::YOU.to_string()), role: Role::User, text: text.clone() });
            n.last_at = now_secs();
            if n.state == RunState::Working {
                self.relay_queue.push(Hand { to, from: talk::YOU_ID, mid, text: text.clone(), hops: 0, prompt: None });
            } else {
                self.deliver(to, talk::YOU_ID, mid, &text, 0, fork && to == origin, ctx);
            }
        }
    }

    /// Ask chat `to` to answer. `from` said `text` to it in shared message `mid` (`talk::YOU_ID` for a person);
    /// the message is already in the shared chat, so the prompt is the shared chat up to it.
    fn deliver(&mut self, to: u64, from: u64, mid: u64, text: &str, hops: u32, fork: bool, ctx: &egui::Context) {
        match self.doc.node(to).map(|n| n.state == RunState::Working) {
            None => return, // the card is gone
            Some(true) => {
                self.relay_queue.push(Hand { to, from, mid, text: text.to_string(), hops, prompt: None });
                return;
            }
            Some(false) => {}
        }
        // The request this message serves: a person's message starts one; a hand-off or question keeps its sender's (tasks.rs: root).
        let root = if from == talk::YOU_ID { mid } else { self.doc.node(from).map(|n| n.root).unwrap_or(0) };
        if let Some(n) = self.doc.node_mut(to) {
            n.root = root;
        }
        let group = talk::group_of(&self.doc, to);
        let speaker = if from == talk::YOU_ID {
            talk::YOU.to_string()
        } else {
            self.doc.node(from).map(|n| n.title.clone()).unwrap_or_default()
        };
        let prompt = self.shared_prompt(&group, mid, &speaker, text);
        self.start(to, mid, prompt, hops, fork, ctx);
        if from != talk::YOU_ID {
            self.flights.push((from, to, self.now));
        }
    }

    /// Ask chat `to` (free now) for an answer to `prompt`; `mid` is the shared message it answers.
    fn start(&mut self, to: u64, mid: u64, prompt: String, hops: u32, fork: bool, ctx: &egui::Context) {
        let Some(n) = self.doc.node_mut(to) else { return };
        n.state = RunState::Working;
        n.stream.clear();
        n.hops = hops;
        let snapshot = n.clone();
        let ask = self.ask_for(&snapshot, prompt, fork, mid);
        self.workers.send(ask, self.tx.clone(), ctx.clone());
        self.working_since.entry(to).or_insert_with(now_secs);
        self.dirty = true;
    }

    /// A direct message for `to` (a chat outside the sender's group): asked now, or queued while it's busy.
    /// The light runs on the connector only when the two cards are linked.
    fn ask_direct(&mut self, to: u64, from: u64, mid: u64, text: &str, hops: u32, prompt: String, ctx: &egui::Context) {
        let Some(busy) = self.doc.node(to).map(|n| n.state == RunState::Working) else { return };
        if busy {
            self.relay_queue.push(Hand { to, from, mid, text: text.to_string(), hops, prompt: Some(prompt) });
        } else {
            self.start(to, mid, prompt, hops, false, ctx);
        }
        if talk::linked(&self.doc, from, to) {
            self.flights.push((from, to, self.now));
        }
    }

    /// `from` wrote to `to`, outside its group: the message shows in `to`'s chat as from `from`, and `to`
    /// answers it once (the answer comes back to `from`, see return_answer). Past the hop limit, it pauses.
    fn send_direct(&mut self, from: u64, to: u64, text: &str, ctx: &egui::Context) {
        let hops = self.doc.node(from).map(|n| n.hops).unwrap_or(0) + 1;
        if !talk::hand_off_allowed(hops, self.doc.settings.max_turns) {
            self.pause_here(from, ctx);
            return;
        }
        let Some(sender) = self.doc.node(from).map(|n| n.title.clone()) else { return };
        let Some(target) = self.doc.node(to).map(|n| n.title.clone()) else { return };
        // The asker's chat shows who asked whom; the receiving chat shows the message labelled with the asker.
        if let Some(n) = self.doc.node_mut(from) {
            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: format!("{sender} → {target}") });
        }
        let mid = self.doc.next_id;
        self.doc.next_id += 1;
        let Some(n) = self.doc.node_mut(to) else { return };
        n.messages.push(Message { group: 0, mid, from: Some(sender.clone()), role: Role::User, text: text.to_string() });
        n.last_at = now_secs();
        self.dm_asks.push((to, from));
        let prompt = format!("{sender} wrote to you directly, outside your group:\n\n{text}\n\nAnswer them directly. Your answer goes back to them.");
        self.ask_direct(to, from, mid, text, hops, prompt, ctx);
    }

    /// The answer to a direct message goes back to the chat that asked, once, as a message from the chat
    /// that answered. The asker then gets one turn to carry on for the user.
    fn return_answer(&mut self, asker: u64, from: u64, answer_mid: u64, text: &str, ctx: &egui::Context) {
        let Some(name) = self.doc.node(from).map(|n| n.title.clone()) else { return };
        let hops = self.doc.node(from).map(|n| n.hops).unwrap_or(0) + 1;
        // In the same group the answer is already in the shared chat under its own number: the asker's card
        // shows a copy of it ("via" who answered), and the asker carries on.
        let same_group = talk::group_key(&self.doc, asker) != 0 && talk::group_key(&self.doc, asker) == talk::group_key(&self.doc, from);
        let mid = if same_group && answer_mid != 0 {
            answer_mid
        } else {
            let m = self.doc.next_id;
            self.doc.next_id += 1;
            m
        };
        if same_group {
            self.copy_shared(asker, mid, &name, text);
        } else {
            let Some(a) = self.doc.node_mut(asker) else { return };
            a.messages.push(Message { group: 0, mid, from: Some(name.clone()), role: Role::User, text: text.to_string() });
            a.last_at = now_secs();
        }
        if !talk::hand_off_allowed(hops, self.doc.settings.max_turns) {
            self.pause_here(asker, ctx);
            return;
        }
        let prompt = if same_group {
            format!("{name} answered your question:\n\n{text}\n\nCarry on from here.")
        } else {
            format!("{name} answered your message:\n\n{text}\n\nCarry on for the user from here.")
        };
        self.ask_direct(asker, from, mid, text, hops, prompt, ctx);
    }

    /// The chain has gone as far as it may: say so in the chat. A task it was doing ends there, failed.
    fn pause_here(&mut self, id: u64, ctx: &egui::Context) {
        if let Some(n) = self.doc.node_mut(id) {
            n.messages.push(Message { group: 0,
                mid: 0,
                from: None,
                role: Role::Notice,
                text: "The conversation paused here: this chain has handed work on as far as it goes. Write to carry it on.".into(),
            });
        }
        let tid = self.doc.node(id).map(|n| n.task).unwrap_or(0);
        if tid != 0 {
            if let Some(n) = self.doc.node_mut(id) {
                if n.state != RunState::Working {
                    n.task = 0;
                }
            }
            self.end_task(tid, tasks::TaskState::Failed, "Paused: the conversation reached its hand-off limit.".into(), 0, ctx);
        }
    }

    fn run_terminal(&mut self, id: u64, ctx: &egui::Context) {
        let Some(n) = self.doc.node_mut(id) else { return };
        let cmd = n.draft.trim().to_string();
        if cmd.is_empty() || n.state == RunState::Working {
            return;
        }
        n.draft.clear();
        if cmd == "cls" || cmd == "clear" {
            n.output.clear();
            return;
        }
        let cwd = if n.cwd.trim().is_empty() {
            std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
        } else {
            PathBuf::from(n.cwd.trim())
        };
        n.output.push_str(&format!("> {cmd}\n"));
        n.state = RunState::Working;
        backend::run_terminal(id, cmd, cwd, self.tx.clone(), ctx.clone());
        self.dirty = true;
    }

    fn take_replies(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            // A reply for a chat on another canvas is handled on that canvas; the view goes back after.
            let node_of = match &ev {
                Event::Partial { node, .. } | Event::Done { node, .. } | Event::Failed { node, .. } | Event::Permission { node, .. } | Event::Term { node, .. } => *node,
            };
            let back = match self.canvas_of_node(node_of) {
                Some(c) if c != self.current => {
                    let prev = self.current;
                    self.switch_canvas(c);
                    Some(prev)
                }
                _ => None,
            };
            let mut finished: Vec<flow::Answered> = vec![];
            match ev {
                Event::Partial { node, text } => {
                    if let Some(n) = self.doc.node_mut(node) {
                        n.stream = text;
                    }
                }
                Event::Done { node, text, session } => {
                    let stopped = self.doc.node(node).and_then(|n| self.doc.tasks.iter().find(|t| t.id == n.task)).is_some_and(|t| t.state == tasks::TaskState::Stopped);
                    if stopped {
                        // The answer to a task that was stopped is dropped: the member is free again, and whoever asked it is told.
                        let asker = talk::take_asker(&mut self.dm_asks, node);
                        if let Some(n) = self.doc.node_mut(node) {
                            n.task = 0;
                            n.stream.clear();
                            n.permission = None;
                            n.state = RunState::Done;
                        }
                        self.perm_replies.remove(&node);
                        if let Some(asker) = asker {
                            self.asker_gets_failure(node, asker, "it was stopped", ctx);
                        }
                        self.start_ready(ctx);
                        self.dirty = true;
                    } else {
                        let parsed = tasks::parse(&text);
                        // The answer is a shared message: it gets its number when it's said. Its tags are hidden.
                        let mid = self.doc.next_id;
                        self.doc.next_id += 1;
                        let key = talk::group_key(&self.doc, node);
                        if let Some(n) = self.doc.node_mut(node) {
                            if !parsed.visible.is_empty() {
                                n.messages.push(Message { group: key, mid, from: None, role: Role::Assistant, text: parsed.visible.clone() });
                            }
                            n.last_at = now_secs();
                            if session.is_some() {
                                n.session = session;
                            }
                            n.stream.clear();
                            n.permission = None;
                            n.state = RunState::Done;
                        }
                        // Unread unless the card is selected on the canvas, or its conversation is open in Agents.
                        if !self.selected.contains(&node) && !self.agent_conv_open(node) {
                            self.unread.insert(node);
                        }
                        self.perm_replies.remove(&node);
                        self.dirty = true;
                        finished.push(flow::Answered { node, mid, text: parsed.visible.clone(), parsed });
                    }
                }
                Event::Failed { node, error } => {
                    self.workflow_failed(node, &error);
                    self.answer_failed(node, &error, ctx);
                    // A direct message that failed: its asker is told and carries on without it.
                    if let Some(asker) = talk::take_asker(&mut self.dm_asks, node) {
                        self.asker_gets_failure(node, asker, "it failed", ctx);
                    }
                    if let Some(n) = self.doc.node_mut(node) {
                        if !n.stream.trim().is_empty() {
                            let partial = std::mem::take(&mut n.stream);
                            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Assistant, text: partial });
                        }
                        n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: error });
                        n.permission = None;
                        n.state = RunState::Failed;
                    }
                    self.perm_replies.remove(&node);
                    self.dirty = true;
                }
                Event::Permission { node, title, options, reply } => {
                    if let Some(n) = self.doc.node_mut(node) {
                        n.permission = Some((title, options));
                        self.perm_replies.insert(node, reply);
                    } else {
                        let _ = reply.send(None);
                    }
                }
                Event::Term { node, text, done } => {
                    if let Some(n) = self.doc.node_mut(node) {
                        n.output.push_str(&text);
                        // Keep the log to the last 200 KB.
                        if n.output.len() > 200_000 {
                            let cut = n.output.len() - 200_000;
                            let cut = (cut..n.output.len()).find(|i| n.output.is_char_boundary(*i)).unwrap_or(cut);
                            n.output = n.output[cut..].to_string();
                        }
                        if done {
                            n.state = RunState::Done;
                            self.dirty = true;
                        }
                    }
                }
            }
            // Groups: an answer's tasks, questions and hand-offs (flow.rs). Workflows: the next step.
            for a in finished {
                let (node, text) = (a.node, a.text.clone());
                self.answer_done(a, ctx);
                self.answered(node, &text, ctx);
            }
            if let Some(prev) = back {
                self.switch_canvas(prev);
            }
        }
    }

    /// Send later: messages whose time has come.
    fn send_due(&mut self, ctx: &egui::Context) {
        if self.doc.scheduled.is_empty() {
            return;
        }
        let t = now_secs();
        let due: Vec<Scheduled> = self.doc.scheduled.iter().filter(|s| s.at <= t).cloned().collect();
        if due.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        self.doc.scheduled.retain(|s| s.at > t);
        for s in due {
            let busy = self.doc.node(s.node).map(|n| n.state == RunState::Working).unwrap_or(true);
            if busy {
                if self.doc.node(s.node).is_some() {
                    self.doc.scheduled.push(Scheduled { at: t + 5.0, ..s });
                }
                continue;
            }
            if let Some(n) = self.doc.node_mut(s.node) {
                let keep = std::mem::replace(&mut n.draft, s.text.clone());
                let now = self.now;
                self.send(s.node, ctx, now);
                if let Some(n) = self.doc.node_mut(s.node) {
                    n.draft = keep;
                }
            }
        }
        self.dirty = true;
    }

    fn handle_acts(&mut self, acts: Vec<Act>, ctx: &egui::Context, now: f64) {
        for a in acts {
            match a {
                Act::Select(id, add) => {
                    if add {
                        if let Some(i) = self.selected.iter().position(|s| *s == id) {
                            self.selected.remove(i);
                        } else {
                            self.selected.push(id);
                        }
                    } else {
                        self.selected = vec![id];
                    }
                }
                Act::Close(id) => self.delete_node(id, now),
                Act::OpenTab(id) => self.open_tab(id),
                Act::Send(id) => self.send(id, ctx, now),
                Act::MoveStart(id) => {
                    if let Some(n) = self.doc.node(id) {
                        self.move_from = Some((id, n.rect()));
                    }
                }
                Act::MoveEnd(id) => {
                    if let (Some((mid, from)), Some(n)) = (self.move_from.take(), self.doc.node(id)) {
                        if mid == id && from != n.rect() {
                            self.undo.push(Op::Moved { id, from, to: n.rect() });
                            self.redo.clear();
                        }
                    }
                    self.dirty = true;
                }
                Act::Changed => self.dirty = true,
                Act::SetProject(id, p) => {
                    if let Some(n) = self.doc.node_mut(id) {
                        n.project = p;
                    }
                    self.dirty = true;
                }
                Act::Focus(id) => self.start_focus(vec![id]),
                Act::Rename(id) => {
                    if let Some(n) = self.doc.node(id) {
                        self.renaming = Some((id, n.title.clone()));
                    }
                }
                Act::ShowOnCanvas(id) => self.show_node(id),
                Act::SetProvider(id, p) => {
                    let mut changed = false;
                    if let Some(n) = self.doc.node_mut(id) {
                        if n.provider != p {
                            n.provider = p.clone();
                            n.model.clear();
                            n.session = None; // another AI starts its own conversation
                            n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: format!("Now talking to {}. It starts a fresh conversation.", providers::def(&p).name) });
                            changed = true;
                        }
                    }
                    if changed {
                        self.workers.drop_chat(id);
                        self.dirty = true;
                    }
                }
                Act::SetComputerUse(id, on) => self.set_computer_use(id, on),
                Act::Permission(id, pick) => {
                    if let Some(tx) = self.perm_replies.remove(&id) {
                        let _ = tx.send(pick.clone());
                    }
                    if let Some(n) = self.doc.node_mut(id) {
                        let what = n.permission.take().map(|p| p.0).unwrap_or_default();
                        n.messages.push(Message { group: 0, mid: 0, from: None, role: Role::Notice, text: format!("{}: {what}", if pick.is_some() { "Allowed" } else { "Denied" }) });
                    }
                }
                Act::Branch(id) => self.branch(id, ctx, now),
                Act::RunTerm(id) => self.run_terminal(id, ctx),
                Act::LinkStart(id) => self.linking = Some(id),
                Act::Disconnect(id) => {
                    self.doc.links.retain(|l| l.from != id && l.to != id);
                    self.relay_queue.retain(|q| q.to != id && q.from != id);
                    self.dirty = true;
                }
                Act::SendLater(id, mins) => {
                    if let Some(n) = self.doc.node_mut(id) {
                        let text = std::mem::take(&mut n.draft);
                        if !text.trim().is_empty() {
                            self.doc.scheduled.push(Scheduled { node: id, at: now_secs() + mins as f64 * 60.0, text });
                            self.toast(format!("It'll send in {}.", if mins < 60 { format!("{mins} min") } else { format!("{} h", mins / 60) }), now);
                            self.dirty = true;
                        }
                    }
                }
                Act::OpenUrl(id) => {
                    if let Some(n) = self.doc.node(id) {
                        ctx.open_url(egui::OpenUrl::new_tab(n.url.trim()));
                    }
                }
            }
        }
    }

    // ---------- keys ----------

    fn keys(&mut self, ctx: &egui::Context, now: f64) {
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        let typing = ctx.egui_wants_keyboard_input();
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::K))) {
            self.palette = if self.palette.is_some() { None } else { Some(PaletteState { query: String::new(), sel: 0, fresh: true }) };
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd_shift(Key::N))) {
            self.add_node(Kind::Note, None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::N))) {
            if matches!(self.tabs.get(self.active), Some(Tab::New(_))) {
                self.pick_new_tab(NewTabKind::Chat);
            } else {
                self.add_node(Kind::Chat, None);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::T))) {
            self.new_tab();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::B))) {
            self.doc.settings.sidebar_open = !self.doc.settings.sidebar_open;
            self.dirty = true;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Comma))) {
            self.settings_open = !self.settings_open;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::W))) && self.active > 0 {
            if let Some(Tab::Board(id)) = self.tabs.get(self.active).copied() {
                self.close_board(id);
            } else {
                self.tabs.remove(self.active);
                self.active -= 1;
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Equals)) || i.consume_shortcut(&cmd(Key::Plus))) {
            self.zoom_by(ZOOM_STEP);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Minus))) {
            self.zoom_by(1.0 / ZOOM_STEP);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num0))) {
            self.zoom_by(1.0 / self.cam.scale);
        }
        if !typing {
            if ctx.input_mut(|i| i.consume_shortcut(&cmd_shift(Key::Z)) || i.consume_shortcut(&cmd(Key::Y))) {
                self.do_redo();
            }
            if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Z))) {
                self.do_undo(now);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
                for id in self.selected.clone() {
                    self.delete_node(id, now);
                }
            }
        }
        let f6 = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6));
        let sf6 = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F6));
        if f6 || sf6 {
            let chats: Vec<u64> = self.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| n.id).collect();
            if !chats.is_empty() {
                let cur = self.selected.first().and_then(|s| chats.iter().position(|c| c == s));
                let next = match cur {
                    Some(i) if f6 => (i + 1) % chats.len(),
                    Some(i) => (i + chats.len() - 1) % chats.len(),
                    None => 0,
                };
                self.show_node(chats[next]);
                self.request_draft_focus = Some(chats[next]);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.palette.is_some() {
                self.palette = None;
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.help_open {
                self.help_open = false;
            } else if self.fanout.is_some() {
                self.fanout = None;
            } else if self.wall_open.is_some() {
                self.wall_open = None;
            } else if self.renaming.is_some() {
                self.renaming = None;
            } else if self.focus.is_some() {
                self.leave_focus();
            } else {
                self.selected.clear();
            }
        }
    }

    // The sidebar, tab strip, search palette, settings, shortcuts and toasts live in app/chrome.rs.

    // ---------- the canvas ----------

    fn canvas(&mut self, ui: &mut Ui, now: f64) {
        let ctx = ui.ctx().clone();
        let pal = self.pal;
        let stage = ui.max_rect();
        self.stage = stage;
        if self.first {
            self.first = false;
            if let Some(b) = self.doc.bounds(None) {
                self.cam = Camera::fit(b, stage, 0.85, 48.0);
            }
        }
        if let Some(to) = self.pending_fly.take() {
            self.fly_to(to, now);
        }
        if self.pending_fly_home {
            self.pending_fly_home = false;
            self.focus = None;
            if let Some(b) = self.doc.bounds(None) {
                self.fly_to(Camera::fit(b, stage, 0.85, 48.0), now);
            }
        }
        if let Some((from, to, t0)) = self.fly {
            let far = ((from.x - to.x).hypot(from.y - to.y) / 1500.0).min(1.0) as f64 + ((from.scale / to.scale).ln().abs() as f64).min(1.0);
            let dur = crate::motion::SLOW * (1.0 + far);
            let t = (((now - t0) / dur) as f32).clamp(0.0, 1.0);
            let e = crate::motion::glide(t);
            self.cam = from.lerp(&to, e);
            if t >= 1.0 {
                self.fly = None;
                self.dirty = true;
            }
            ctx.request_repaint();
        }

        let painter = ui.painter_at(stage);
        painter.rect_filled(stage, 0.0, pal.canvas);
        {
            let look = &self.doc.settings.look;
            if look.background != Background::Plain {
                let animated = look.moves(look.motion_background);
                crate::motion::background(&painter, stage, look.background, pal.accent, pal.dark, look.shade, if animated { now } else { 12.0 });
                if animated {
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                }
            }
        }
        if self.focus.is_none() {
            self.draw_grid(&painter, stage);
        }
        {
            let look = &self.doc.settings.look;
            if look.moves(look.motion_menus) {
                self.ripples.retain(|(_, t0)| now - t0 < 0.5);
                for (p, t0) in &self.ripples {
                    crate::motion::ripple(&painter, *p, now - t0, pal.accent_text);
                }
                if !self.ripples.is_empty() {
                    ctx.request_repaint();
                }
            } else {
                self.ripples.clear();
            }
        }

        let bg = ui.interact(stage, Id::new("stage-bg"), Sense::click_and_drag());
        let in_focus = self.focus.is_some();
        let cam = self.cam;

        if !in_focus {
            // Project frames behind the cards.
            for p in self.doc.projects.clone() {
                if let Some(r) = self.doc.project_rect(&p.name) {
                    let sr = Rect::from_min_max(cam.to_screen(stage, r.min), cam.to_screen(stage, r.max));
                    let col = hex(PROJECT_COLORS[p.color % PROJECT_COLORS.len()]);
                    let rad = (16.0 * cam.scale).clamp(4.0, 24.0);
                    painter.rect(sr, rad, col.gamma_multiply(0.06), Stroke::new(1.2, col.gamma_multiply(0.55)), StrokeKind::Inside);
                    // The name sits in the GROUP_HEAD row above the frame.
                    painter.text(
                        sr.min + vec2(4.0 * cam.scale, -GROUP_HEAD * 0.5 * cam.scale),
                        Align2::LEFT_CENTER,
                        &p.name,
                        FontId::proportional((18.0 * cam.scale).max(9.0)),
                        col,
                    );
                }
            }
            if bg.dragged() {
                self.cam.x += bg.drag_delta().x;
                self.cam.y += bg.drag_delta().y;
                self.fly = None;
            }
            if bg.drag_stopped() {
                self.dirty = true;
            }
            if bg.clicked() || bg.double_clicked() {
                if let Some(p) = bg.interact_pointer_pos() {
                    self.ripples.push((p, now));
                }
            }
            if bg.double_clicked() {
                if let Some(p) = bg.interact_pointer_pos() {
                    self.add_node(Kind::Chat, Some(p));
                }
            } else if bg.clicked() {
                self.selected.clear();
                self.renaming = None;
            }
            let mut ctx_new = None;
            let mut ctx_with: Option<(String, Pos2)> = None;
            let mut ask_several = false;
            let mut fit = false;
            let mut trio_at: Option<Pos2> = None;
            bg.context_menu(|ui| {
                let at = ui.ctx().input(|i| i.pointer.press_origin()).unwrap_or(stage.center());
                // Add node: everything a canvas can hold, made where you right-clicked.
                ui.menu_button("Add node", |ui| {
                    if ui.button("Chat").clicked() {
                        ctx_new = Some((Kind::Chat, at));
                        ui.close();
                    }
                    ui.menu_button("Chat with", |ui| {
                        for p in PROVIDERS {
                            if ui.button(p.name).clicked() {
                                ctx_with = Some((p.id.to_string(), at));
                                ui.close();
                            }
                        }
                    });
                    if ui.button("Note").clicked() {
                        ctx_new = Some((Kind::Note, at));
                        ui.close();
                    }
                    if ui.button("Terminal").clicked() {
                        ctx_new = Some((Kind::Terminal, at));
                        ui.close();
                    }
                    if ui.button("Web page").clicked() {
                        ctx_new = Some((Kind::Web, at));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Three AIs talking: Codex · Claude · Gemini").on_hover_text("Three chats side by side, connected in a circle, so each one's answer goes to the next").clicked() {
                        trio_at = Some(at);
                        ui.close();
                    }
                });
                if ui.button("Ask several AIs at once…").clicked() {
                    ask_several = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Fit everything").clicked() {
                    fit = true;
                    ui.close();
                }
            });
            if fit {
                self.fit_all();
            }
            if let Some(at) = trio_at {
                self.add_talking_group(&["codex", "claude", "gemini"], at);
            }
            if let Some((p, at)) = ctx_with {
                self.add_node_with(Kind::Chat, Some(at), &p);
            }
            if ask_several {
                let d = self.doc.settings.default_provider.clone();
                self.fanout = Some((String::new(), vec![d]));
            }
            if let Some((k, p)) = ctx_new {
                self.ctx_new = Some((k, p));
            }
            if let Some((k, p)) = self.ctx_new.take() {
                self.add_node(k, Some(p));
            }
            self.wheel(&ctx, stage);
        }

        self.draw_links(ui, stage, now);

        // Cards.
        let projects: Vec<String> = self.doc.projects.iter().map(|p| p.name.clone()).collect();
        let mate_colors = self.mate_colors();
        let cam = self.cam;
        let far = cam.scale < READ_SCALE;
        let mut all_acts = vec![];
        let mut thumbs: Vec<(u64, Rect)> = vec![];
        let order: Vec<(u64, Rect, TSTransform)> = if let Some(f) = self.focus.clone() {
            let k = focus::VIEW_SCALE;
            let bx = focus::focus_box(stage);
            let ids: Vec<u64> = f.iter().copied().filter(|id| self.doc.node(*id).is_some()).collect();
            // A card shown at `place` (screen px), laid out as if `as_size` (screen px) at 72%.
            let shown = |id: u64, place: Rect, as_size: egui::Vec2| {
                let local = Rect::from_min_size(Pos2::ZERO, as_size / k);
                (id, local, TSTransform::new(place.min.to_vec2(), place.width() / local.width()))
            };
            match self.focus_view {
                FocusView::Tiles => {
                    let sizes: Vec<(f32, f32)> = ids.iter().filter_map(|id| self.doc.node(*id)).map(|n| (n.w, n.h)).collect();
                    let tiles = focus::tiles(stage, &sizes);
                    ids.iter().zip(tiles).map(|(id, t)| shown(*id, t, t.size())).collect()
                }
                FocusView::Stage => {
                    let main = self.focus_main.filter(|m| ids.contains(m)).unwrap_or(ids[0]);
                    let side: Vec<u64> = ids.iter().copied().filter(|i| *i != main).collect();
                    let (mrect, slots) = focus::stage_layout(bx, side.len());
                    let mut v = vec![shown(main, mrect, mrect.size())];
                    for (id, s) in side.iter().zip(slots) {
                        v.push(shown(*id, s, mrect.size()));
                        thumbs.push((*id, s));
                    }
                    v
                }
                FocusView::Strip => {
                    let (cols, max) = focus::strip_layout(bx, ids.len());
                    self.strip_offset = self.strip_offset.clamp(0.0, max);
                    let off = self.strip_offset;
                    ids.iter()
                        .zip(cols)
                        .map(|(id, c)| (*id, c.translate(vec2(-off, 0.0))))
                        .filter(|(_, c)| c.intersects(stage))
                        .map(|(id, c)| shown(id, c, c.size()))
                        .collect()
                }
                FocusView::Wall => {
                    let (open, cells) = focus::wall_layout(bx, ids.len());
                    match self.wall_open.filter(|o| ids.contains(o)) {
                        Some(o) => vec![shown(o, open, open.size())],
                        None => {
                            for (id, c) in ids.iter().zip(cells.iter()) {
                                thumbs.push((*id, *c));
                            }
                            ids.iter().zip(cells).map(|(id, c)| shown(*id, c, open.size())).collect()
                        }
                    }
                }
            }
        } else {
            let tr = TSTransform::new(stage.center().to_vec2() + vec2(cam.x, cam.y), cam.scale);
            self.doc
                .nodes
                .iter()
                .filter(|n| {
                    let sr = Rect::from_min_max(cam.to_screen(stage, n.rect().min), cam.to_screen(stage, n.rect().max));
                    sr.intersects(stage)
                })
                .map(|n| (n.id, n.rect(), tr))
                .collect()
        };
        let mut screen_rects: Vec<(u64, Rect)> = vec![];
        // A focus coming up, going away or changing view: tiles glide from where they were (ui/canvas/focus.ts
        // GLIDE_MS, a 75 ms time constant), for a moment, then sit exactly where the layout puts them.
        let look = self.doc.settings.look.clone();
        let sig = format!("{:?}|{:?}|{:?}|{:?}|{:?}", self.focus, self.focus_view, self.wall_open, self.focus_main, self.focus.is_some());
        if sig != self.focus_sig {
            self.focus_sig = sig;
            self.transition = now;
        }
        let gliding = look.moves(look.motion_focus) && now - self.transition < 0.6;
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);
        let k = 1.0 - (-dt / crate::motion::GLIDE_TAU).exp();
        let hover_layer = ctx.input(|i| i.pointer.hover_pos()).and_then(|p| ctx.layer_id_at(p));
        // A card shows as linked only when its link's other end is on the canvas too.
        let linked: std::collections::HashSet<u64> = self
            .doc
            .links
            .iter()
            .filter(|l| self.doc.node(l.from).is_some() && self.doc.node(l.to).is_some())
            .flat_map(|l| [l.from, l.to])
            .collect();
        let sched: HashMap<u64, f64> = self.doc.scheduled.iter().map(|s| (s.node, s.at - now_secs())).collect();
        let mut new_shown = HashMap::new();
        if gliding {
            ctx.request_repaint();
        }
        for (id, local, tr) in order {
            let Some(idx) = self.doc.nodes.iter().position(|n| n.id == id) else { continue };
            let target = tr * local;
            let mut place = target;
            if gliding {
                if let Some(prev) = self.shown.get(&id) {
                    place = Rect::from_min_max(prev.min + (target.min - prev.min) * k, prev.max + (target.max - prev.max) * k);
                }
            }
            // A new card comes in: from 92% and transparent to full size (the slow duration), the size on a
            // GSAP back.out so it lands with a little spring.
            let born = self.doc.nodes[idx].born;
            let menus_on = look.moves(look.motion_menus);
            let enter = crate::motion::progress(now, born, crate::motion::SLOW, menus_on);
            if enter < 1.0 {
                ctx.request_repaint();
            }
            new_shown.insert(id, place);
            let thumb = thumbs.iter().any(|(t, _)| *t == id);
            let area_id = Id::new(("card-area", id, in_focus, self.focus_view as u8, thumb));
            let layer = egui::LayerId::new(Order::Middle, area_id);
            let hovered = hover_layer == Some(layer);
            // A hovered card lifts 3 px on a critically damped spring (and its shadow deepens, see card.rs).
            let hover_k = if in_focus || thumb { 0.0 } else { crate::motion::hover(&ctx, Id::unique(("card-hover-lift", id)), hovered, menus_on) };
            let s = 0.92 + 0.08 * crate::motion::back_out_s(enter, 1.2);
            let shown_rect = Rect::from_center_size(place.center() - vec2(0.0, 3.0 * hover_k), place.size() * s);
            // The card's own coordinates (local) onto where it shows: x ↦ shown.min + (x − local.min)·sc.
            let sc = shown_rect.width() / local.width().max(1.0);
            let tr = TSTransform::new(shown_rect.min.to_vec2() - local.min.to_vec2() * sc, sc);
            screen_rects.push((id, shown_rect));
            let clip = tr.inverse() * stage;
            let renaming = &mut self.renaming;
            let node = &mut self.doc.nodes[idx];
            let selected = self.selected.contains(&id);
            let pos = local.min;
            let is_linked = linked.contains(&id);
            let scheduled_in = sched.get(&id).copied();
            let resp = egui::Area::new(area_id)
                .fixed_pos(pos)
                .order(Order::Middle)
                .constrain(false)
                .movable(false)
                .interactable(!thumb)
                .show(&ctx, |ui| {
                    ui.set_clip_rect(clip);
                    if enter < 1.0 {
                        ui.set_opacity(enter);
                    }
                    let r = Rect::from_min_size(pos, local.size());
                    let _ = ui.allocate_rect(r, Sense::hover());
                    let mut cx = CardCtx {
                        pal,
                        selected,
                        far: far && !in_focus,
                        in_tab: false,
                        in_focus,
                        time: now,
                        projects: &projects,
                        mate_colors: &mate_colors,
                        renaming,
                        hovered,
                        pulses: look.moves(look.motion_pulses),
                        mascot_moves: look.moves(look.motion_mascot),
                        text_scale: look.chat_text,
                        linked: is_linked,
                        scheduled_in,
                        mascot_on: look.mascot,
                        mascot_style: look.mascot_style,
                        mascot_scale: look.mascot_size.scale(),
                        menus_motion: look.moves(look.motion_menus),
                    };
                    card::card_ui(ui, node, r, &mut cx)
                });
            ctx.set_transform_layer(resp.response.layer_id, tr);
            if self.raise == Some(id) {
                ctx.move_to_top(resp.response.layer_id);
            }
            if !thumb {
                all_acts.extend(resp.inner);
            }
        }
        self.shown = new_shown;
        // Cards on their way out: a quick fade and shrink (the base duration).
        let base = crate::motion::BASE;
        self.leaving.retain(|(_, _, t0)| now - t0 < base);
        for (n, r, t0) in &self.leaving {
            let t = crate::motion::glide(((now - t0) / base) as f32);
            let rr = Rect::from_center_size(r.center(), r.size() * (1.0 - 0.06 * t));
            let a = 1.0 - t;
            let p = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::new("leaving"))).with_clip_rect(stage);
            p.rect(rr, CornerRadius::same(16), pal.app.gamma_multiply(a), Stroke::new(1.0, pal.line.gamma_multiply(a)), StrokeKind::Inside);
            p.text(rr.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, &n.title, FontId::proportional(13.0), pal.text.gamma_multiply(a));
            ctx.request_repaint();
        }
        // Drawing a connection: a live curve from the chat's handle to the pointer; let go on another chat.
        if let Some(src) = self.linking {
            let from_rect = self.shown.get(&src).copied();
            let pointer = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
            if let (Some(a), Some(p)) = (from_rect, pointer) {
                let target = screen_rects
                    .iter()
                    .rev()
                    .find(|(id, r)| *id != src && r.contains(p) && self.doc.node(*id).map(|n| n.kind == Kind::Chat).unwrap_or(false))
                    .map(|(id, r)| (*id, *r));
                let col = self.doc.node(src).map(|n| crate::motion::provider_color(&n.provider)).unwrap_or(pal.accent);
                let b = target.map(|t| t.1).unwrap_or(Rect::from_center_size(p, vec2(2.0, 2.0)));
                let pts = crate::motion::link_curve(a, b);
                let lp = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("link-draw"))).with_clip_rect(stage);
                for seg in pts.windows(2) {
                    lp.line_segment([seg[0], seg[1]], Stroke::new(2.5, col));
                }
                lp.circle_filled(p, 5.0, col);
                if let Some((_, r)) = target {
                    lp.rect_stroke(r.expand(3.0), CornerRadius::same(14), Stroke::new(2.0, col), StrokeKind::Outside);
                }
                if ctx.input(|i| i.pointer.any_released()) {
                    if let Some((to, _)) = target {
                        if !talk::linked(&self.doc, src, to) {
                            self.doc.links.push(Link { from: src, to });
                            if let Some((_, r)) = target {
                                let ca = self.doc.node(src).map(|n| crate::motion::provider_color(&n.provider)).unwrap_or(pal.accent);
                                let cb = self.doc.node(to).map(|n| crate::motion::provider_color(&n.provider)).unwrap_or(pal.accent);
                                self.sparks.push((pos2(r.min.x, r.center().y), now, ca, cb));
                            }
                            let names = (self.doc.node(src).map(|n| n.title.clone()).unwrap_or_default(), self.doc.node(to).map(|n| n.title.clone()).unwrap_or_default());
                            self.toast(format!("Connected: {} and {} now talk in one group. Name each other with @ to hand work on.", names.0, names.1), now);
                            self.dirty = true;
                        }
                    }
                    self.linking = None;
                }
                ctx.request_repaint();
            }
            if !ctx.input(|i| i.pointer.any_down()) && !ctx.input(|i| i.pointer.any_released()) {
                self.linking = None;
            }
        }
        {
            let look = &self.doc.settings.look;
            self.sparks.retain(|s| now - s.1 < 0.7);
            if look.moves(look.motion_menus) && !self.sparks.is_empty() {
                let lp = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("sparks"))).with_clip_rect(stage);
                for (p, t0, a, b) in &self.sparks {
                    crate::motion::sparks(&lp, *p, now - t0, *a, *b);
                }
                ctx.request_repaint();
            }
        }
        // Thumbnails (Stage's side cards, the Wall's cells) take a press as a whole: Stage brings that
        // card forward, the Wall opens it.
        for (id, r) in &thumbs {
            let resp = egui::Area::new(Id::new(("thumb-hit", *id)))
                .fixed_pos(r.min)
                .order(Order::Foreground)
                .constrain(false)
                .show(&ctx, |ui| {
                    let resp = ui.allocate_rect(Rect::from_min_size(r.min, r.size()), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_stroke(*r, CornerRadius::same(8), Stroke::new(1.5, pal.accent_text), StrokeKind::Outside);
                    }
                    resp
                });
            if resp.inner.clicked() {
                match self.focus_view {
                    FocusView::Stage => self.focus_main = Some(*id),
                    FocusView::Wall => self.wall_open = Some(*id),
                    _ => {}
                }
                self.selected = vec![*id];
            }
        }
        // Strip scrolls sideways: Shift+wheel, or a sideways swipe.
        if in_focus && self.focus_view == FocusView::Strip && ui.rect_contains_pointer(stage) {
            let d = ctx.input(|i| i.smooth_scroll_delta());
            let dx = if ctx.input(|i| i.modifiers.shift) { d.y + d.x } else { d.x };
            if dx != 0.0 {
                self.strip_offset -= dx;
            }
        }
        self.raise = None;
        if let Some(id) = self.request_draft_focus.take() {
            ctx.memory_mut(|m| m.request_focus(Id::new(("draft", id))));
            self.raise = Some(id);
        }
        self.handle_acts(all_acts, &ctx, now);

        self.screen_rects = screen_rects;
        self.tool_column(&ctx, stage);
        self.selection_bar(&ctx, stage);
        self.focus_band(&ctx, stage);
        self.talking_pill(&ctx, stage);
    }

    fn draw_grid(&self, painter: &egui::Painter, stage: Rect) {
        let style = self.doc.settings.grid;
        if style == GridStyle::None {
            return;
        }
        let s = self.cam.scale.max(GRID_MIN_SCALE);
        let period = GRID_PX * s;
        let origin = stage.center() + vec2(self.cam.x, self.cam.y);
        let x0 = origin.x - ((origin.x - stage.min.x) / period).floor() * period;
        let y0 = origin.y - ((origin.y - stage.min.y) / period).floor() * period;
        let col = self.pal.grid;
        // A soft spotlight: dots near the pointer swell and brighten in the accent.
        let look = &self.doc.settings.look;
        let spot = if look.moves(look.motion_menus) { painter.ctx().input(|i| i.pointer.hover_pos()).filter(|p| stage.contains(*p)) } else { None };
        let reach = 130.0f32;
        let lit = self.pal.accent_text;
        match style {
            GridStyle::Dots => {
                let r = (1.1 * s.sqrt()).clamp(0.7, 1.6);
                let mut y = y0;
                while y < stage.max.y {
                    let mut x = x0;
                    while x < stage.max.x {
                        let p = pos2(x, y);
                        match spot.map(|q| q.distance(p)).filter(|d| *d < reach) {
                            Some(d) => {
                                let k = 1.0 - d / reach;
                                let k = k * k;
                                painter.circle_filled(p, r * (1.0 + 0.9 * k), lit.gamma_multiply(0.18 + 0.5 * k));
                            }
                            None => {
                                painter.circle_filled(p, r, col);
                            }
                        }
                        x += period;
                    }
                    y += period;
                }
            }
            GridStyle::Lines => {
                let st = Stroke::new(1.0, col.gamma_multiply(0.5));
                let mut x = x0;
                while x < stage.max.x {
                    painter.line_segment([pos2(x, stage.min.y), pos2(x, stage.max.y)], st);
                    x += period;
                }
                let mut y = y0;
                while y < stage.max.y {
                    painter.line_segment([pos2(stage.min.x, y), pos2(stage.max.x, y)], st);
                    y += period;
                }
            }
            GridStyle::None => {}
        }
    }

    fn wheel(&mut self, ctx: &egui::Context, stage: Rect) {
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        if !stage.contains(p) || self.palette.is_some() {
            return;
        }
        // Over a card the card scrolls itself; Ctrl zooms anywhere.
        let over_card = ctx.layer_id_at(p).map(|l| l.order == Order::Middle).unwrap_or(false);
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                let px = match unit {
                    egui::MouseWheelUnit::Point => delta,
                    egui::MouseWheelUnit::Line => delta * 40.0,
                    egui::MouseWheelUnit::Page => delta * stage.height(),
                };
                if modifiers.command || modifiers.ctrl {
                    let notch = match unit {
                        egui::MouseWheelUnit::Line => delta.y * 100.0,
                        _ => delta.y,
                    };
                    // A browser's deltaY is the opposite sign of egui's content delta: exp(-deltaY * rate).
                    let k = (notch * WHEEL_ZOOM_RATE).exp();
                    self.cam = self.cam.zoom_at(stage, self.cam.scale * k, p);
                    self.fly = None;
                    self.dirty = true;
                } else if !over_card {
                    let d = if modifiers.shift && px.x == 0.0 { vec2(px.y, 0.0) } else { px };
                    self.cam.x += d.x;
                    self.cam.y += d.y;
                    self.fly = None;
                    self.dirty = true;
                }
            }
        }
    }

    /// The canvas toolbar: one floating pill at the bottom centre of the stage, buttons in groups with a hairline
    /// between them. It rises into place when the canvas opens; buttons light up round on hover and dip on press.
    fn tool_column(&mut self, ctx: &egui::Context, stage: Rect) {
        if self.focus.is_some() {
            return;
        }
        let pal = self.pal;
        let look = &self.doc.settings.look;
        let moving = look.moves(look.motion_menus);
        crate::theme::kit::set_motion(moving);
        let groups: [&[(Icon, &str, u8)]; 4] = [
            &[(Icon::Chat, "New chat (Ctrl+N)", 0)],
            &[(Icon::Plus, "Zoom in (Ctrl+=)", 1), (Icon::Minus, "Zoom out (Ctrl+-)", 2)],
            &[(Icon::Undo, "Undo (Ctrl+Z)", 3), (Icon::Redo, "Redo (Ctrl+Y)", 4)],
            &[(Icon::Fit, if self.canvas_only { "Show the sidebar and tabs" } else { "Canvas only" }, 5), (Icon::Help, "Shortcuts", 6)],
        ];
        let (can_undo, can_redo) = (!self.undo.is_empty(), !self.redo.is_empty());
        let mut pressed: Option<u8> = None;
        // It rises 18 px into place on a back-out ease the first time it is shown.
        let born = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with::<f64>(Id::unique("toolpill-born"), || self.now));
        let e = crate::motion::progress(self.now, born + 0.12, crate::motion::SLOW * 1.6, moving);
        if e < 1.0 {
            ctx.request_repaint();
        }
        let rise = (1.0 - crate::motion::back_out(e)) * 18.0;
        let pos = pos2(stage.center().x, stage.max.y - 18.0 + rise);
        egui::Area::new(Id::unique("tool-column")).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos).order(Order::Foreground).constrain(false).show(ctx, |ui| {
            ui.set_opacity(crate::motion::power2_out(e));
            egui::Frame::new()
                .fill(pal.surface(2))
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(CornerRadius::same(24))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .shadow(pal.shadow(2))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                        for (gi, g) in groups.iter().enumerate() {
                            if gi > 0 {
                                let (r, _) = ui.allocate_exact_size(vec2(9.0, 32.0), Sense::hover());
                                ui.painter().line_segment([r.center_top() + vec2(0.0, 8.0), r.center_bottom() - vec2(0.0, 8.0)], Stroke::new(1.0, pal.line));
                            }
                            for (icon, tip, code) in g.iter() {
                                let (br, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                                let off = (*code == 3 && !can_undo) || (*code == 4 && !can_redo);
                                let resp = ui.interact(br, Id::unique(("tool", *code)), if off { Sense::hover() } else { Sense::click() }).on_hover_text(*tip);
                                let h = crate::motion::hover(ui.ctx(), Id::unique(("tool-h", *code)), resp.hovered() && !off, moving);
                                let down = crate::motion::press(ui.ctx(), Id::unique(("tool-d", *code)), resp.is_pointer_button_down_on() && !off, moving);
                                if h > 0.0 {
                                    ui.painter().circle_filled(br.center(), 17.0 * (1.0 - 0.1 * down), pal.text.gamma_multiply(0.09 * h));
                                }
                                let col = if off { pal.muted.gamma_multiply(0.35) } else { lerp_color(pal.muted, pal.text, h) };
                                icons::draw(ui.painter(), *icon, br.center(), 17.0 * (1.0 - 0.1 * down), col);
                                if !off {
                                    resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() {
                                    pressed = Some(*code);
                                }
                            }
                        }
                    });
                });
        });
        let now = ctx.input(|i| i.time);
        match pressed {
            Some(0) => {
                self.add_node(Kind::Chat, None);
            }
            Some(1) => self.zoom_by(ZOOM_STEP),
            Some(2) => self.zoom_by(1.0 / ZOOM_STEP),
            Some(3) => self.do_undo(now),
            Some(4) => self.do_redo(),
            Some(5) => self.canvas_only = !self.canvas_only,
            Some(6) => self.help_open = true,
            _ => {}
        }
    }

    /// The selection toolbar: centred
    /// 7 px above the selected cards, kept 8 px inside the stage, under them when there is no room above.
    /// Its buttons are 25 by 24; its zoom is the cards' own text size, not the camera's.
    fn selection_bar(&mut self, ctx: &egui::Context, stage: Rect) {
        if self.selected.is_empty() || self.palette.is_some() {
            return;
        }
        let rects: Vec<Rect> = self.screen_rects.iter().filter(|(id, _)| self.selected.contains(id)).map(|(_, r)| *r).collect();
        let Some(sel) = rects.iter().copied().reduce(|a, b| a.union(b)) else { return };
        if !sel.intersects(stage) {
            return;
        }
        let pal = self.pal;
        let many = self.selected.len() > 1;
        let in_focus = self.focus.is_some();
        let any_deletable = self.selected.iter().any(|id| self.doc.node(*id).map(|n| !n.permanent).unwrap_or(false));
        let zoom_now = self.selected.first().and_then(|id| self.doc.node(*id)).map(|n| n.zoom).unwrap_or(CONTENT_ZOOM_DEFAULT);
        let chats_selected = self.selected.iter().filter(|id| self.doc.node(**id).map(|n| n.kind == Kind::Chat).unwrap_or(false)).count();
        let bar_w = 8.0 + if many { 64.0 } else { 0.0 } + if chats_selected >= 2 { 27.0 } else { 0.0 } + if in_focus { 0.0 } else { 27.0 } + 27.0 + 8.0 + 27.0 + 44.0 + 27.0;
        let bar_h = 32.0;
        let mut left = sel.min.x + (sel.width() - bar_w) / 2.0;
        left = left.max(stage.min.x + 8.0).min(stage.max.x - bar_w - 8.0);
        let mut top = sel.min.y - bar_h - 7.0;
        if top < stage.min.y + 8.0 {
            top = (sel.max.y + 7.0).min(stage.max.y - bar_h - 8.0);
        }
        let mut act: Option<u8> = None;
        egui::Area::new(Id::new("selection-bar")).fixed_pos(pos2(left.round(), top.round())).order(Order::Foreground).constrain(false).show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.raised)
                .stroke(Stroke::new(1.0, pal.text.gamma_multiply(0.18)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(4))
                .shadow(egui::epaint::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if pal.dark { 120 } else { 40 }) })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let line = pal.line;
                        let div = |ui: &mut Ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(6.0, 24.0), Sense::hover());
                            ui.painter().line_segment([r.center_top() + vec2(0.0, 4.0), r.center_bottom() - vec2(0.0, 4.0)], Stroke::new(1.0, line));
                        };
                        if many {
                            ui.add_sized([56.0, 24.0], egui::Label::new(RichText::new(format!("{} cards", self.selected.len())).size(10.5).strong().color(pal.muted)));
                            div(ui);
                        }
                        if chats_selected >= 2 && icons::button(ui, Icon::Link, 25.0, pal.muted, pal.selected, "Connect these chats so they talk to each other").clicked() {
                            act = Some(9);
                        }
                        if !in_focus && icons::button(ui, Icon::Focus, 25.0, pal.muted, pal.selected, "Focus on these").clicked() {
                            act = Some(0);
                        }
                        let del = ui.add_enabled_ui(any_deletable, |ui| icons::button(ui, Icon::Bin, 25.0, pal.muted, pal.selected, "Delete (Ctrl+Z brings it back)")).inner;
                        if del.clicked() {
                            act = Some(1);
                        }
                        div(ui);
                        if icons::button(ui, Icon::Minus, 25.0, pal.muted, pal.selected, "Smaller text").clicked() {
                            act = Some(2);
                        }
                        let pct = format!("{}%", (zoom_now * 100.0).round());
                        if ui
                            .add_sized([42.0, 24.0], egui::Button::new(RichText::new(pct).size(10.5).color(pal.muted)).frame(false))
                            .on_hover_text("Text size back to 112%")
                            .clicked()
                        {
                            act = Some(4);
                        }
                        if icons::button(ui, Icon::Plus, 25.0, pal.muted, pal.selected, "Bigger text").clicked() {
                            act = Some(3);
                        }
                    });
                });
        });
        let now = ctx.input(|i| i.time);
        match act {
            Some(0) => self.start_focus(self.selected.clone()),
            Some(9) => self.connect_selected(),
            Some(1) => {
                for id in self.selected.clone() {
                    self.delete_node(id, now);
                }
            }
            Some(k @ 2..=4) => {
                for id in self.selected.clone() {
                    if let Some(n) = self.doc.node_mut(id) {
                        n.zoom = match k {
                            2 => step_content_zoom(n.zoom, -1),
                            3 => step_content_zoom(n.zoom, 1),
                            _ => CONTENT_ZOOM_DEFAULT,
                        };
                    }
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    /// A focus's top band: its name and a way out.
    fn focus_band(&mut self, ctx: &egui::Context, stage: Rect) {
        let Some(f) = &self.focus else { return };
        let pal = self.pal;
        let n = f.len();
        let mut leave = false;
        let view = self.focus_view;
        let wall_open = self.wall_open.is_some();
        let mut new_view = None;
        let mut strip_step = 0.0f32;
        let mut back = false;
        let mut name = self.save_focus_name.clone();
        let mut save = false;
        let mut start_save = false;
        egui::Area::new(Id::new("focus-band")).fixed_pos(pos2(stage.min.x + 14.0, stage.min.y + 8.0)).order(Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.raised)
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if pal.dark { 100 } else { 30 }) })
                .show(ui, |ui| ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Focus · {n} cards")).size(13.0).color(pal.muted));
                ui.add_space(8.0);
                // The ways a focus shows (Tiles, Stage, Strip and Wall).
                for v in FocusView::ALL {
                    if ui.selectable_label(view == v, RichText::new(v.name()).size(12.0)).clicked() {
                        new_view = Some(v);
                    }
                }
                ui.add_space(8.0);
                if view == FocusView::Strip {
                    if ui.small_button("<").on_hover_text("Shift+wheel scrolls too").clicked() {
                        strip_step = -1.0;
                    }
                    if ui.small_button(">").clicked() {
                        strip_step = 1.0;
                    }
                }
                if view == FocusView::Wall && wall_open {
                    if ui.button(RichText::new("Back to the wall").size(12.0)).clicked() {
                        back = true;
                    }
                }
                match &mut name {
                    Some(buf) => {
                        let te = ui.add(egui::TextEdit::singleline(buf).desired_width(140.0));
                        if !te.has_focus() && !te.lost_focus() {
                            te.request_focus();
                        }
                        if ui.button("Save").clicked() || (te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                            save = true;
                        }
                    }
                    None => {
                        if ui.button(RichText::new("Save focus").size(12.0)).on_hover_text("Keep this set of cards by name").clicked() {
                            start_save = true;
                        }
                    }
                }
                if ui.button(RichText::new("Leave focus (Esc)").size(12.0)).clicked() {
                    leave = true;
                }
            }));
        });
        if let Some(v) = new_view {
            self.focus_view = v;
            self.wall_open = None;
        }
        if strip_step != 0.0 {
            let (cols, _) = focus::strip_layout(focus::focus_box(stage), n);
            let pitch = cols.get(1).map(|c| c.min.x - cols[0].min.x).unwrap_or(focus::STRIP_MIN);
            self.strip_offset = ((self.strip_offset / pitch).round() + strip_step).max(0.0) * pitch;
        }
        if back {
            self.wall_open = None;
        }
        if start_save {
            self.save_focus_name = Some(format!("Focus {}", self.doc.saved_focuses.len() + 1));
        } else {
            self.save_focus_name = name.clone();
        }
        if save {
            if let (Some(nm), Some(ids)) = (name.filter(|s| !s.trim().is_empty()), self.focus.clone()) {
                self.doc.saved_focuses.push(SavedFocus { name: nm.trim().to_string(), ids, view });
                self.toast("Saved. Find it in the sidebar or with Ctrl+K.", ctx.input(|i| i.time));
                self.dirty = true;
            }
            self.save_focus_name = None;
        }
        if leave {
            self.leave_focus();
        }
    }

    // ---------- a card as a tab ----------

    fn page(&mut self, ui: &mut Ui, id: u64, now: f64) {
        let ctx = ui.ctx().clone();
        let pal = self.pal;
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.app);
        let w = full.width().min(820.0);
        let rect = Rect::from_center_size(full.center(), vec2(w, full.height() - 24.0));
        let projects: Vec<String> = self.doc.projects.iter().map(|p| p.name.clone()).collect();
        let mate_colors = self.mate_colors();
        if self.doc.node(id).is_none() {
            ui.label("This card was deleted.");
            return;
        }
        let mut cui = ui.new_child(UiBuilder::new().max_rect(rect));
        let look = self.doc.settings.look.clone();
        let linked = self.doc.links.iter().any(|l| (l.from == id && self.doc.node(l.to).is_some()) || (l.to == id && self.doc.node(l.from).is_some()));
        let scheduled_in = self.doc.scheduled.iter().find(|s| s.node == id).map(|s| s.at - now_secs());
        let renaming = &mut self.renaming;
        let Some(node) = self.doc.nodes.iter_mut().find(|n| n.id == id) else { return };
        let mut cx = CardCtx {
            pal,
            selected: false,
            far: false,
            in_tab: true,
            in_focus: false,
            time: now,
            projects: &projects,
                        mate_colors: &mate_colors,
            renaming,
            hovered: false,
            pulses: look.moves(look.motion_pulses),
            mascot_moves: look.moves(look.motion_mascot),
            text_scale: look.chat_text,
            linked,
            scheduled_in,
            mascot_on: look.mascot,
            mascot_style: look.mascot_style,
            mascot_scale: look.mascot_size.scale(),
            menus_motion: look.moves(look.motion_menus),
        };
        let acts = card::card_ui(&mut cui, node, rect, &mut cx);
        if let Some(fid) = self.request_draft_focus.take() {
            ctx.memory_mut(|m| m.request_focus(Id::new(("draft", fid))));
        }
        self.handle_acts(acts, &ctx, now);
    }

    // ---------- search palette ----------

    fn palette_items(&self) -> Vec<(String, String, PAction)> {
        let mut v = vec![];
        for n in &self.doc.nodes {
            let kind = match n.kind {
                Kind::Chat => "Chat",
                Kind::Note => "Note",
                Kind::Terminal => "Terminal",
                Kind::Web => "Web page",
            };
            let where_ = n.project.clone().unwrap_or_else(|| "Home".into());
            v.push((n.title.clone(), format!("{kind} · {where_}"), PAction::Show(n.id)));
        }
        for p in &self.doc.projects {
            v.push((p.name.clone(), "Project".into(), PAction::ShowProject(p.name.clone())));
        }
        for s in self.slots.iter().filter(|s| s.id != 0 && !s.open) {
            v.push((s.name.clone(), "Canvas (closed)".into(), PAction::OpenBoard(s.id)));
        }
        let cmds: [(&str, &str, PAction); 14] = [
            ("New chat", "Ctrl+N", PAction::NewChat),
            ("New tab", "Ctrl+T", PAction::NewTab),
            ("New canvas", "", PAction::NewCanvas),
            ("New note", "Ctrl+Shift+N", PAction::NewNote),
            ("New project", "", PAction::NewProject),
            ("Focus on the selected cards", "", PAction::FocusSelected),
            ("Focus on every card", "", PAction::FocusAll),
            ("Leave focus", "Esc", PAction::LeaveFocus),
            ("Fit everything", "", PAction::Fit),
            ("Zoom to 100%", "Ctrl+0", PAction::Zoom100),
            ("Show or hide the sidebar", "Ctrl+B", PAction::ToggleSidebar),
            ("Switch light / dark", "", PAction::ToggleTheme),
            ("Settings", "Ctrl+,", PAction::Settings),
            ("Undo", "Ctrl+Z", PAction::Undo),
        ];
        for (a, b, c) in cmds {
            v.push((a.to_string(), format!("Command {b}"), c));
        }
        let more: [(&str, &str, PAction); 4] = [
            ("Ask several AIs at once", "Command", PAction::AskSeveral),
            ("New terminal", "Command", PAction::NewTerminal),
            ("New web page card", "Command", PAction::NewWeb),
            ("Save this focus", "Command", PAction::SaveFocus),
        ];
        for (a, b, c) in more {
            v.push((a.to_string(), b.to_string(), c));
        }
        for p in PROVIDERS {
            v.push((format!("New chat with {}", p.name), "Command".into(), PAction::NewChatWith(p.id.to_string())));
        }
        v.push(("Three AIs talking: Codex · Claude · Gemini".into(), "Add node".into(), PAction::Trio));
        v.push(("Connect the selected chats".into(), "Command".into(), PAction::ConnectSelected));
        v.push(("Stop the chats talking".into(), "Command".into(), PAction::StopTalking));
        for b in Background::ALL {
            v.push((format!("Background: {}", b.name()), "Look".into(), PAction::Bg(b)));
        }
        v.push(("Skin: Classic".into(), "Look".into(), PAction::Skin("classic".into())));
        for k in crate::skins::SKINS {
            v.push((format!("Skin: {}", k.name), "Look".into(), PAction::Skin(k.id.to_string())));
        }
        for c in crate::theme::CardStyle::ALL {
            v.push((format!("Cards: {}", c.name()), "Look".into(), PAction::Cards(c)));
        }
        for m in MascotStyle::ALL {
            v.push((format!("Mascot: {}", m.name()), "Look".into(), PAction::Mascot(m)));
        }
        v.push(("Install Drift on this computer".into(), "Setup".into(), PAction::Setup(true)));
        v.push(("Uninstall Drift".into(), "Setup".into(), PAction::Setup(false)));
        for fv in FocusView::ALL {
            v.push((format!("Focus view: {}", fv.name()), "Command".into(), PAction::FocusView(fv)));
        }
        for (i, f) in self.doc.saved_focuses.iter().enumerate() {
            v.push((f.name.clone(), format!("Saved focus · {} cards · {}", f.ids.len(), f.view.name()), PAction::OpenSaved(i)));
        }
        for n in self.doc.trash.iter().rev() {
            let days = ((now_secs() - n.deleted_at.unwrap_or(0.0)) / 86400.0).floor();
            let when = if days < 1.0 { "today".to_string() } else { format!("{days} days ago") };
            v.push((format!("Restore “{}”", n.title), format!("Deleted {when}"), PAction::Restore(n.id)));
        }
        v
    }

    fn run_paction(&mut self, a: PAction, now: f64) {
        match a {
            PAction::Show(id) => self.reveal(id, true),
            PAction::NewCanvas => self.new_canvas(),
            PAction::NewTab => self.new_tab(),
            PAction::OpenBoard(id) => self.open_board(id),
            PAction::ShowProject(p) => self.show_project(&p),
            PAction::NewChat => {
                self.add_node(Kind::Chat, None);
            }
            PAction::NewNote => {
                self.add_node(Kind::Note, None);
            }
            PAction::NewProject => {
                self.doc.settings.sidebar_open = true;
                self.side_view = SideView::Projects;
                self.new_project = Some(String::new());
            }
            PAction::FocusSelected => self.start_focus(self.selected.clone()),
            PAction::FocusAll => self.start_focus(self.doc.nodes.iter().map(|n| n.id).collect()),
            PAction::LeaveFocus => self.leave_focus(),
            PAction::Fit => {
                self.show_canvas_tab();
                self.fit_all();
            }
            PAction::Zoom100 => self.zoom_by(1.0 / self.cam.scale),
            PAction::ToggleSidebar => self.doc.settings.sidebar_open = !self.doc.settings.sidebar_open,
            PAction::ToggleTheme => {
                self.doc.settings.theme = if self.doc.settings.theme == ThemeMode::Dark { ThemeMode::Light } else { ThemeMode::Dark };
            }
            PAction::Settings => self.settings_open = true,
            PAction::Restore(id) => self.restore(id),
            PAction::Undo => self.do_undo(now),
            PAction::NewChatWith(p) => {
                self.add_node_with(Kind::Chat, None, &p);
            }
            PAction::NewTerminal => {
                self.add_node(Kind::Terminal, None);
            }
            PAction::NewWeb => {
                self.add_node(Kind::Web, None);
            }
            PAction::AskSeveral => {
                let d = self.doc.settings.default_provider.clone();
                self.fanout = Some((String::new(), vec![d]));
            }
            PAction::FocusView(v) => {
                self.focus_view = v;
                self.wall_open = None;
                if self.focus.is_none() {
                    let ids = if self.selected.is_empty() { self.doc.nodes.iter().map(|n| n.id).collect() } else { self.selected.clone() };
                    self.start_focus(ids);
                }
            }
            PAction::OpenSaved(i) => {
                if let Some(f) = self.doc.saved_focuses.get(i).cloned() {
                    self.focus_view = f.view;
                    self.wall_open = None;
                    self.start_focus(f.ids);
                }
            }
            PAction::Trio => {
                let at = self.stage.center();
                self.add_talking_group(&["codex", "claude", "gemini"], at);
            }
            PAction::ConnectSelected => self.connect_selected(),
            PAction::StopTalking => self.stop_talking(),
            PAction::Bg(b) => self.doc.settings.look.background = b,
            PAction::Skin(k) => self.doc.settings.look.skin = k,
            PAction::Setup(install) => open_setup(install),
            PAction::Cards(c) => self.doc.settings.look.card_style = c,
            PAction::Mascot(m) => {
                self.doc.settings.look.mascot_style = m;
                self.doc.settings.look.mascot = true;
            }
            PAction::SaveFocus => {
                if self.focus.is_none() && !self.selected.is_empty() {
                    let ids = self.selected.clone();
                    self.start_focus(ids);
                }
                if self.focus.is_some() {
                    self.save_focus_name = Some(format!("Focus {}", self.doc.saved_focuses.len() + 1));
                }
            }
        }
        self.dirty = true;
    }

    // ---------- connected chats ("three people talking") ----------

    /// Chats side by side, each connected to the next in a circle: what one answers is said to the next.
    fn add_talking_group(&mut self, ids: &[&str], at: Pos2) {
        let gap = 70.0;
        let n = ids.len() as f32;
        let total = n * NEW_CHAT_SIZE.x + (n - 1.0) * gap;
        let start = self.cam.to_canvas(self.stage, at) - vec2(total / 2.0, NEW_CHAT_SIZE.y / 2.0);
        let start = self.doc.free_spot(start, vec2(total, NEW_CHAT_SIZE.y));
        let mut made = vec![];
        for (i, p) in ids.iter().enumerate() {
            let id = self.doc.next_id;
            self.doc.next_id += 1;
            let mut node = Node::new(id, Kind::Chat, providers::def(p).name, start + vec2(i as f32 * (NEW_CHAT_SIZE.x + gap), 0.0), NEW_CHAT_SIZE);
            node.provider = p.to_string();
            node.born = self.now + i as f64 * 0.08;
            let others: Vec<&str> = ids.iter().filter(|x| *x != p).map(|x| providers::def(x).name).collect();
            node.messages.push(Message { group: 0,
                mid: 0,
                from: None,
                role: Role::Notice,
                text: format!("Connected with {}. Write to any of them, or name one with @ to hand it work.", others.join(" and ")),
            });
            self.undo.push(Op::Created(node.clone()));
            self.doc.nodes.push(node);
            made.push(id);
        }
        for i in 0..made.len() {
            let (a, b) = (made[i], made[(i + 1) % made.len()]);
            if made.len() > 1 && !talk::linked(&self.doc, a, b) {
                self.doc.links.push(Link { from: a, to: b });
            }
        }
        self.selected = made.clone();
        self.request_draft_focus = made.get(made.len() / 2).copied();
        if let Some(b) = self.doc.bounds(Some(&made)) {
            self.pending_fly = Some(Camera::fit(b, self.stage, 1.0, 80.0));
        }
        self.dirty = true;
    }

    /// Join the selected chats into one group: linked left to right, a chain (links have no direction).
    fn connect_selected(&mut self) {
        let mut chats: Vec<(f32, u64)> = self
            .selected
            .iter()
            .filter_map(|id| self.doc.node(*id))
            .filter(|n| n.kind == Kind::Chat)
            .map(|n| (n.x, n.id))
            .collect();
        chats.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let ids: Vec<u64> = chats.into_iter().map(|c| c.1).collect();
        if ids.len() < 2 {
            return;
        }
        let mut added = 0;
        for w in ids.windows(2) {
            if !talk::linked(&self.doc, w[0], w[1]) {
                self.doc.links.push(Link { from: w[0], to: w[1] });
                added += 1;
            }
        }
        let msg = if added == 0 {
            "Those chats are already connected.".to_string()
        } else {
            format!("Connected {} chats into one group. Name one with @ to hand it work.", ids.len())
        };
        self.toast(msg, self.now);
        self.dirty = true;
    }

    /// Hand-offs waiting for a chat that's free again.
    fn flush_relays(&mut self, ctx: &egui::Context) {
        let ready: Vec<usize> = self
            .relay_queue
            .iter()
            .enumerate()
            .filter(|(_, q)| self.doc.node(q.to).map(|n| n.state != RunState::Working).unwrap_or(false))
            .map(|(i, _)| i)
            .collect();
        let mut sent = std::collections::HashSet::new();
        let mut keep = vec![];
        for (i, q) in self.relay_queue.drain(..).enumerate() {
            if ready.contains(&i) && sent.insert(q.to) {
                keep.push((true, q));
            } else {
                keep.push((false, q));
            }
        }
        for (go, q) in keep {
            if go {
                match q.prompt {
                    Some(prompt) => self.start(q.to, q.mid, prompt, q.hops, false, ctx),
                    None => self.deliver(q.to, q.from, q.mid, &q.text, q.hops, false, ctx),
                }
            } else {
                self.relay_queue.push(q);
            }
        }
    }

    /// While connected chats are talking: who, and Stop.
    fn talking_pill(&mut self, ctx: &egui::Context, stage: Rect) {
        let talking: Vec<u64> = self
            .doc
            .nodes
            .iter()
            .filter(|n| n.state == RunState::Working && n.hops > 0 && n.hops <= self.doc.settings.max_turns)
            .map(|n| n.id)
            .collect();
        if talking.is_empty() && self.relay_queue.is_empty() {
            return;
        }
        let pal = self.pal;
        let now = self.now;
        let names: Vec<String> = talking.iter().filter_map(|id| self.doc.node(*id)).map(|n| n.title.clone()).collect();
        let turn = self.doc.nodes.iter().filter(|n| n.state == RunState::Working).map(|n| n.hops).max().unwrap_or(0);
        let max = self.doc.settings.max_turns;
        let mut stop = false;
        let pulses = self.doc.settings.look.moves(self.doc.settings.look.motion_pulses);
        egui::Area::new(Id::new("talking-pill")).fixed_pos(pos2(stage.center().x, stage.min.y + 12.0)).pivot(Align2::CENTER_TOP).order(Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.raised)
                .stroke(Stroke::new(1.0, pal.accent_text.gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::symmetric(12, 6))
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if pal.dark { 110 } else { 36 }) })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        if pulses {
                            crate::motion::pulse_halo(ui.painter(), r.center(), 4.0, pal.accent, now, false);
                        }
                        ui.painter().circle_filled(r.center(), 4.0, pal.accent_text);
                        let who = if names.is_empty() { "Waiting for a free chat".to_string() } else { format!("{} talking", names.join(", ")) };
                        ui.label(RichText::new(format!("{who} · turn {turn} of {max}")).size(12.5).color(pal.text));
                        if ui.button(RichText::new("Stop").size(12.0)).clicked() {
                            stop = true;
                        }
                    });
                });
        });
        if stop {
            self.stop_talking();
        }
    }

    /// Stop connected chats handing messages on (what's already asked still comes back).
    fn stop_talking(&mut self) {
        self.relay_queue.clear();
        let max = self.doc.settings.max_turns;
        for n in &mut self.doc.nodes {
            n.hops = max + 1;
        }
        self.toast("Stopped. Write to a chat to start again.", self.now);
    }

    /// The connectors between chats: an S-curve from one card's side to the other, in one card's colour
    /// fading to the other's, with no arrow (links have no direction). A light travels along it while a
    /// message is on its way. Hover one for its ×.
    fn draw_links(&mut self, ui: &mut Ui, stage: Rect, now: f64) {
        if self.doc.links.is_empty() {
            return;
        }
        let pal = self.pal;
        let look = self.doc.settings.look.clone();
        let flowing = look.moves(look.motion_flights);
        let painter = ui.painter_at(stage);
        let rect_of = |id: u64| -> Option<Rect> {
            if self.focus.is_some() {
                self.shown.get(&id).copied()
            } else {
                self.doc.node(id).map(|n| Rect::from_min_max(self.cam.to_screen(stage, n.rect().min), self.cam.to_screen(stage, n.rect().max)))
            }
        };
        let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
        let mut remove: Option<usize> = None;
        // Hand-offs stay "on their way" while the listener works on it.
        self.flights.retain(|(_, to, t0)| now - t0 < 0.8 || self.doc.node(*to).map(|n| n.state == RunState::Working).unwrap_or(false));
        // Links have no direction: one line per pair of chats, however it was drawn.
        let links = self.doc.links.clone();
        for (i, l) in links.iter().enumerate() {
            if links[..i].iter().any(|p| talk::same_pair(p, l)) {
                continue;
            }
            let (Some(a), Some(b)) = (rect_of(l.from), rect_of(l.to)) else { continue };
            if !a.union(b).intersects(stage) {
                continue;
            }
            let (Some(na), Some(nb)) = (self.doc.node(l.from), self.doc.node(l.to)) else { continue };
            let ca = crate::motion::provider_color(&na.provider);
            let cb = crate::motion::provider_color(&nb.provider);
            let pts = crate::motion::link_curve(a, b);
            let near = pointer.map(|p| pts.iter().any(|q| q.distance(p) < 8.0)).unwrap_or(false);
            // The light runs from whoever's message is on its way.
            let flight = self.flights.iter().find(|f| talk::same_pair(&Link { from: f.0, to: f.1 }, l)).map(|f| f.0);
            let active = flight.is_some();
            let mut light = pts.clone();
            if flight == Some(l.to) {
                light.reverse();
            }
            let w = if near || active { 3.0 } else { 2.0 };
            // A faint halo under the line, so it reads as a lit wire over the canvas.
            for (k, seg) in pts.windows(2).enumerate() {
                let t = k as f32 / (pts.len() - 1) as f32;
                painter.line_segment([seg[0], seg[1]], Stroke::new(w + 4.0, lerp_color(ca, cb, t).gamma_multiply(if near || active { 0.16 } else { 0.07 })));
            }
            for (k, seg) in pts.windows(2).enumerate() {
                let t = k as f32 / (pts.len() - 1) as f32;
                let col = lerp_color(ca, cb, t).gamma_multiply(if near || active { 0.95 } else { 0.6 });
                painter.line_segment([seg[0], seg[1]], Stroke::new(w, col));
            }
            // No arrow: a link has no direction. A bright light travels along it while a message is on its way.
            if flowing && active {
                for j in 0..3 {
                    let t = (((now * 0.9) + j as f64 * 0.12) % 1.0) as f32;
                    let p = crate::motion::along(&light, t);
                    let col = lerp_color(ca, cb, t);
                    painter.circle_filled(p, 7.0 - j as f32 * 1.5, col.gamma_multiply(0.25));
                    painter.circle_filled(p, 3.5 - j as f32 * 0.8, col);
                }
            }
            if near {
                let mid = crate::motion::along(&pts, 0.5);
                let r = Rect::from_center_size(mid, vec2(20.0, 20.0));
                let resp = ui.interact(r, Id::new(("link-x", l.from, l.to)), Sense::click()).on_hover_text("Disconnect");
                painter.circle_filled(mid, 10.0, pal.raised);
                painter.circle_stroke(mid, 10.0, Stroke::new(1.0, pal.line));
                icons::draw(&painter, Icon::Close, mid, 11.0, if resp.hovered() { pal.danger } else { pal.muted });
                if resp.clicked() {
                    remove = Some(i);
                }
            }
        }
        if let Some(i) = remove {
            self.doc.links.remove(i);
            self.dirty = true;
        }
        if !self.flights.is_empty() || flowing {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    /// "Ask several AIs": one message, a chat for each AI picked.
    fn fanout_ui(&mut self, ctx: &egui::Context, now: f64) {
        let Some((mut prompt, mut picks)) = self.fanout.take() else { return };
        let pal = self.pal;
        let mut open = true;
        let mut go = false;
        egui::Window::new("Ask several AIs")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .frame(
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.line))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(16))
                    .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(if pal.dark { 140 } else { 44 }) }),
            )
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(RichText::new("The same message goes to each AI you tick, each in its own chat, side by side.").size(12.5).color(pal.muted));
                ui.add(egui::TextEdit::multiline(&mut prompt).desired_rows(4).desired_width(f32::INFINITY).hint_text("Your message"));
                ui.horizontal_wrapped(|ui| {
                    for p in PROVIDERS {
                        let mut on = picks.iter().any(|x| x == p.id);
                        if ui.checkbox(&mut on, p.name).changed() {
                            if on {
                                picks.push(p.id.to_string());
                            } else {
                                picks.retain(|x| x != p.id);
                            }
                        }
                    }
                });
                let ok = !prompt.trim().is_empty() && !picks.is_empty();
                if ui.add_enabled(ok, egui::Button::new(RichText::new(format!("Ask {} AIs", picks.len())).color(pal.on_accent)).fill(pal.accent)).clicked() {
                    go = true;
                }
            });
        if go {
            self.fan_out(prompt, picks, ctx, now);
        } else if open {
            self.fanout = Some((prompt, picks));
        }
    }

    /// Whether each AI is ready (found on this computer, or has what it needs).
    fn refresh_status(&mut self) {
        self.status_cache = PROVIDERS
            .iter()
            .map(|p| {
                let cfg = self.doc.settings.providers.get(p.id).cloned().unwrap_or_default();
                let key = self.keys.get(p.id).cloned().unwrap_or_default();
                (p.id.to_string(), providers::status(p, &cfg, &key))
            })
            .collect();
    }

}

/// Open the setup wizard (this same program with --install or --uninstall), in its own window.
fn open_setup(install: bool) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg(if install { "--install" } else { "--uninstall" }).spawn();
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

#[allow(dead_code)]
fn paint_trunc(ui: &Ui, left_center: Pos2, text: &str, size: f32, col: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(10.0));
    let g = ui.painter().layout_job(job);
    let p = pos2(left_center.x, left_center.y - g.size().y / 2.0);
    ui.painter().galley(p, g, col);
}

#[allow(clippy::too_many_arguments)]
/// The sidebar's row height, from the look's density.
static ROW_H: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(28);

/// The mascot's style for the sidebar rows (set each frame from the look).
static MASCOT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn mascot_style() -> MascotStyle {
    MascotStyle::ALL[(MASCOT.load(Ordering::Relaxed) as usize).min(MascotStyle::ALL.len() - 1)]
}

fn row_h() -> f32 {
    ROW_H.load(Ordering::Relaxed) as f32
}

#[allow(dead_code)]
fn dock_btn(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, tip: &str) -> egui::Response {
    let w = 36.0 + label.len() as f32 * 7.4;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let k = ui.ctx().animate_bool_with_time(resp.id.with("dock-hover"), resp.hovered(), 0.12);
    if k > 0.0 {
        ui.painter().rect_filled(r, 8.0, (if resp.is_pointer_button_down_on() { pal.press } else { pal.hover }).gamma_multiply(k));
    }
    let col = lerp_color(pal.muted, pal.text, k);
    icons::draw(ui.painter(), icon, pos2(r.min.x + 16.0, r.center().y), 15.0, col);
    ui.painter().text(pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.0), col);
    resp.on_hover_text(tip)
}

impl eframe::App for DriftApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.now = now;
        self.frames += 1;
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // The look cross-fades when the theme, accent, skin or card style changes.
        {
            let s = &self.doc.settings;
            let target = Palette::themed(s.theme, s.accent, &s.look.skin, s.look.card_style);
            if target != self.pal_target {
                self.pal_from = self.pal;
                self.pal_target = target;
                self.pal_at = now;
            }
            let k = crate::motion::progress(now, self.pal_at, crate::motion::SLOW * 1.6, s.look.moves(s.look.motion_menus));
            self.pal = if k >= 1.0 { self.pal_target } else { self.pal_from.lerp(&self.pal_target, k) };
            if k < 1.0 {
                ctx.request_repaint();
            }
        }
        self.pal.apply(&ctx);
        {
            let look = &self.doc.settings.look;
            ROW_H.store(look.density.row() as u32, Ordering::Relaxed);
            MASCOT.store(MascotStyle::ALL.iter().position(|m| *m == look.mascot_style).unwrap_or(0) as u8, Ordering::Relaxed);
            let z = look.ui.clamp(0.85, 1.25);
            if (ctx.zoom_factor() - z).abs() > 1e-3 {
                ctx.set_zoom_factor(z);
            }
        }
        // The canvas tab on screen decides which canvas is loaded (a card tab keeps the canvas it came from).
        match self.tabs.get(self.active).copied() {
            Some(Tab::Canvas) => self.switch_canvas(0),
            Some(Tab::Board(id)) => self.switch_canvas(id),
            _ => {}
        }
        self.take_replies(&ctx);
        self.flush_relays(&ctx);
        self.start_ready(&ctx);
        self.send_due(&ctx);
        self.tick_workflows(&ctx);
        self.keys(&ctx, now);

        let pal = self.pal;
        // The icon rail, then the list panel (it glides open and shut), then the slim tab bar.
        if !self.canvas_only {
            egui::Panel::left("rail")
                .exact_size(chrome::RAIL_W)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(chrome::rail_fill(&pal)))
                .show_inside(ui, |ui| self.rail(ui, now));
        }
        // The list panel belongs to the canvas: the Agents and Workflows views have their own lists.
        let on_canvas = self.screen == Screen::Canvas;
        let side_k = chrome::sidebar_progress(&ctx, self.doc.settings.sidebar_open && !self.canvas_only && on_canvas, &self.doc.settings.look);
        if side_k > 0.001 {
            egui::Panel::left("sidebar")
                .exact_size(chrome::SIDEBAR_W * side_k)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(pal.chrome))
                .show_inside(ui, |ui| self.sidebar(ui, now));
        }
        // A chat you open is read: it leaves the Unread list.
        {
            let open_card = match self.tabs.get(self.active) {
                Some(Tab::Card(id)) => Some(*id),
                _ => None,
            };
            let selected = &self.selected;
            self.unread.retain(|id| !selected.contains(id) && open_card != Some(*id));
        }
        if !self.canvas_only {
        egui::Panel::top("titlebar")
            .exact_size(38.0)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(pal.chrome))
            .show_inside(ui, |ui| self.titlebar(ui));
        } else {
            let look = &self.doc.settings.look;
            chrome::floating_window_buttons(&ctx, &pal, look.moves(look.motion_menus));
        }
        let tab = self.tabs.get(self.active).copied().unwrap_or(Tab::Canvas);
        // Switching between the canvas, a tab, Agents and Workflows cross-fades: the new view comes up from 55% over the slow duration.
        if self.prev_view != Some((self.screen, tab)) {
            if self.prev_view.is_some() {
                self.view_changed = now;
            }
            self.prev_view = Some((self.screen, tab));
        }
        let look = &self.doc.settings.look;
        let view_k = crate::motion::progress(now, self.view_changed, crate::motion::SLOW, look.moves(look.motion_menus));
        if view_k < 1.0 {
            ctx.request_repaint();
        }
        // Screenshot only: --shot-view mascots shows every mascot style in a grid instead of the view.
        let mascot_shot = self.shot.is_some() && SHOT_OPTS.get().and_then(|o| o.view.as_deref()) == Some("mascots");
        egui::CentralPanel::no_frame().show_inside(ui, |ui| {
            if mascot_shot {
                crate::motion::shot_grid(ui, &pal, now);
                return;
            }
            if view_k < 1.0 {
                ui.set_opacity(0.55 + 0.45 * crate::motion::power2_out(view_k));
            }
            match (self.screen, tab) {
                (Screen::Agents, _) => self.agents_view(ui, now),
                (Screen::Workflows, _) => self.workflows_view(ui, now),
                (Screen::Canvas, Tab::Canvas) | (Screen::Canvas, Tab::Board(_)) => self.canvas(ui, now),
                (Screen::Canvas, Tab::Card(id)) => self.page(ui, id, now),
                (Screen::Canvas, Tab::New(id)) => self.new_tab_page(ui, id, now),
            }
        });
        self.agents_modals(&ctx, now);
        self.palette_ui(&ctx, now);
        self.settings_ui(&ctx);
        self.help_ui(&ctx);
        self.fanout_ui(&ctx, now);
        self.toast_ui(&ctx, now);

        if self.doc.nodes.iter().any(|n| n.state == RunState::Working) {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            // The mascot blinks and bobs, and status pulses breathe: repaint for those only while they're on,
            // so an idle canvas with them off stays at zero CPU.
            let look = &self.doc.settings.look;
            if (look.mascot && look.moves(look.motion_mascot)) || look.moves(look.motion_pulses) {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }

        // Saving.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { .. } | egui::Event::PointerButton { .. }))) {
            self.dirty = true;
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if let Some(path) = &self.path {
            if self.dirty && (now - self.last_save > 1.5 || closing) {
                self.doc.camera = Some(self.cam);
                self.doc.save(path);
                self.dirty = false;
                self.last_save = now;
            }
        }

        // No Windows frame: the edges resize the window, and a hairline keeps it apart from what's behind.
        chrome::window_edges(&ctx, &self.pal);

        // --screenshot: draw ~120 frames, save the window's picture, exit. With --shot-at-ms, a new chat
        // appears on frame 4 and the picture is taken that many ms after it, while it is still coming in.
        let at_ms = SHOT_OPTS.get().and_then(|o| o.at_ms);
        if at_ms.is_some() && self.frames == 4 && self.shot.is_some() {
            self.add_node(Kind::Chat, None);
            if let Some(s) = &mut self.shot {
                s.t0 = Some(self.now);
            }
        }
        if let Some(shot) = &mut self.shot {
            ctx.request_repaint();
            let ready = match (at_ms, shot.t0) {
                (Some(ms), Some(t0)) => self.now - t0 >= ms as f64 / 1000.0,
                (Some(_), None) => false,
                (None, _) => self.frames >= 120,
            };
            if ready && !shot.requested {
                shot.requested = true;
                let path = shot.path.clone();
                let done = shot.done.clone();
                let ctx2 = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.size;
                    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    if let Err(e) = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
                        eprintln!("couldn't save the screenshot: {e}");
                    }
                    done.store(true, Ordering::SeqCst);
                    ctx2.request_repaint();
                })));
            }
            if shot.done.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if self.frames > 3000 {
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;

    /// Each canvas keeps its own cards, and a card id is never reused across canvases (chats answer by id).
    #[test]
    fn canvases_keep_their_own_cards_and_ids_stay_unique() {
        let mut app = DriftApp::new(Some(PathBuf::from("unused.png")));
        let home_cards = app.doc.nodes.len();
        app.new_canvas();
        assert_eq!(app.current, 1);
        assert!(app.doc.nodes.is_empty(), "a new canvas starts empty");
        let board_card = app.add_node(Kind::Chat, None);
        app.switch_canvas(0);
        assert_eq!(app.doc.nodes.len(), home_cards, "home keeps its own cards");
        assert!(app.doc.node(board_card).is_none(), "the board's card isn't on home");
        let home_card = app.add_node(Kind::Chat, None);
        assert_ne!(home_card, board_card, "ids are unique across canvases");
        app.switch_canvas(1);
        assert!(app.doc.node(board_card).is_some(), "the board keeps its card");
        assert!(app.doc.node(home_card).is_none(), "home's card isn't on the board");
        assert_eq!(app.canvas_of_node(home_card), Some(0));
        assert_eq!(app.canvas_of_node(board_card), Some(1));
    }

    /// The "New tab" page: each pick replaces it with what it made, in the same place in the strip.
    #[test]
    fn new_tab_picks_replace_the_new_tab() {
        let mut app = DriftApp::new(Some(PathBuf::from("unused.png")));
        // A pick does nothing when the tab on screen isn't a New tab.
        let before = app.tabs.len();
        app.pick_new_tab(NewTabKind::Chat);
        assert_eq!(app.tabs.len(), before);

        // Two New tabs get their own numbers.
        app.new_tab();
        app.new_tab();
        assert_eq!(app.tabs.iter().filter(|t| matches!(t, Tab::New(_))).count(), 2);
        assert!(matches!(app.tabs[app.active], Tab::New(2)));
        let chats = app.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).count();

        // New chat: a chat tab takes its place, and one chat more exists.
        let at = app.active;
        app.pick_new_tab(NewTabKind::Chat);
        assert_eq!(app.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).count(), chats + 1);
        assert_eq!(app.active, at);
        let Tab::Card(chat) = app.tabs[at] else { panic!("the chat is a tab where the New tab was") };
        assert!(app.doc.node(chat).is_some_and(|n| n.kind == Kind::Chat));
        assert_eq!(app.tabs.iter().filter(|t| matches!(t, Tab::New(_))).count(), 1, "the other New tab stays");

        // New note.
        app.active = app.tabs.iter().position(|t| matches!(t, Tab::New(_))).unwrap();
        let at = app.active;
        app.pick_new_tab(NewTabKind::Note);
        let Tab::Card(note) = app.tabs[at] else { panic!("the note is a tab where the New tab was") };
        assert!(app.doc.node(note).is_some_and(|n| n.kind == Kind::Note));
        assert!(!app.tabs.iter().any(|t| matches!(t, Tab::New(_))));

        // New canvas: a canvas tab takes the place of the New tab, and it is on screen and empty.
        app.new_tab();
        let at = app.active;
        app.pick_new_tab(NewTabKind::Canvas);
        assert!(matches!(app.tabs[at], Tab::Board(_)));
        assert_eq!(app.active, at);
        assert!(app.doc.nodes.is_empty());

        // New focus on an empty canvas makes a chat and focuses on it.
        app.new_tab();
        app.pick_new_tab(NewTabKind::Focus);
        assert_eq!(app.focus.as_ref().map(|f| f.len()), Some(1));
        assert!(!app.tabs.iter().any(|t| matches!(t, Tab::New(_))));
    }

    #[test]
    fn a_message_between_linked_chats_shows_in_both_cards_once_in_the_shared_chat() {
        let mut app = DriftApp::new(Some(PathBuf::from("unused.png")));
        let a = app.add_node(Kind::Chat, None);
        let b = app.add_node(Kind::Chat, None);
        app.doc.node_mut(a).unwrap().title = "thinke".into();
        app.doc.node_mut(b).unwrap().title = "New chat 1".into();
        app.doc.links.push(crate::model::Link { from: b, to: a });
        let key = talk::group_key(&app.doc, a);
        assert_ne!(key, 0);
        // thinke's answer names New chat 1 on a line of its own: it is in thinke's card.
        let mid = app.doc.next_id;
        app.doc.next_id += 1;
        let text = "Sending one:\n\n@New chat 1 Hi from thinke.";
        app.doc.node_mut(a).unwrap().messages.push(Message { group: key, mid, from: None, role: Role::Assistant, text: text.into() });
        // Delivered: New chat 1's card holds it too, as a message to it from thinke.
        app.copy_shared(b, mid, "thinke", text);
        app.copy_shared(b, mid, "thinke", text);
        let got: Vec<&Message> = app.doc.node(b).unwrap().messages.iter().filter(|m| m.mid == mid).collect();
        assert_eq!(got.len(), 1, "copied once");
        assert_eq!((got[0].role, got[0].from.as_deref()), (Role::User, Some("thinke")));
        // The shared chat still has it once, said by thinke.
        let group = talk::group_of(&app.doc, a);
        let lines: Vec<(String, String)> = talk::transcript(&app.doc, &group, u64::MAX, 50).into_iter().filter(|(_, t)| t == text).collect();
        assert_eq!(lines, vec![("thinke".to_string(), text.to_string())]);
        assert_eq!(talk::group_log(&app.doc, &group, 50).iter().filter(|l| l.mid == mid).count(), 1);
    }
}
