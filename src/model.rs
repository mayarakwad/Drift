// The canvas's data: chats, notes, projects, the camera and the bin.
use crate::theme::{Accent, GridStyle, ThemeMode};
use egui::{pos2, vec2, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MIN_SCALE: f32 = 0.15;
pub const MAX_SCALE: f32 = 2.5;
pub const FAR_SCALE: f32 = 0.25;
pub const READ_SCALE: f32 = 0.33;
pub const WHEEL_ZOOM_RATE: f32 = 0.0012;
pub const ZOOM_STEP: f32 = 1.2;
pub const GRID_PX: f32 = 26.0;
pub const GRID_MIN_SCALE: f32 = 0.25;
pub const NEW_CHAT_SIZE: Vec2 = vec2(420.0, 540.0);
pub const NEW_NOTE_SIZE: Vec2 = vec2(320.0, 260.0);
pub const RESTORE_DAYS: f64 = 3.0;
/// Project frames: room between a frame and its cards, room above it for its name.
pub const GROUP_PAD: f32 = 40.0;
pub const GROUP_HEAD: f32 = 48.0;
/// A card's own text size.
pub const CONTENT_ZOOM_DEFAULT: f32 = 1.12;
pub const CONTENT_ZOOM_MIN: f32 = 0.2;
pub const CONTENT_ZOOM_MAX: f32 = 4.0;
/// The zoom a card is shown at by "show": never below this.
pub const REVEAL_MIN_SCALE: f32 = 0.9;
/// Showing a project: margin round it, never past 100%.
pub const PROJECT_SHOW_MARGIN: f32 = 64.0;

pub fn clamp_content_zoom(z: f32) -> f32 {
    let z = if z.is_finite() && z > 0.0 { z } else { CONTENT_ZOOM_DEFAULT };
    (z.clamp(CONTENT_ZOOM_MIN, CONTENT_ZOOM_MAX) * 100.0).round() / 100.0
}

/// One step of a card's text size: 10% steps up to 200%, 25% steps above.
pub fn step_content_zoom(z: f32, dir: i32) -> f32 {
    let z = clamp_content_zoom(z);
    let e = 1e-4;
    let next = if dir > 0 {
        if z < 2.0 - e { (z + 0.1).min(2.0) } else { ((z + e) / 0.25).floor() * 0.25 + 0.25 }
    } else if z > 2.0 + e {
        (((z - e) / 0.25).ceil() * 0.25 - 0.25).max(2.0)
    } else {
        z - 0.1
    };
    clamp_content_zoom(next)
}

/// The title bar and chat box follow the text size only between 100% and 200%.
pub fn bars_zoom(z: f32) -> f32 {
    z.clamp(1.0, 2.0)
}

fn default_zoom() -> f32 {
    CONTENT_ZOOM_DEFAULT
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { x: 0.0, y: 0.0, scale: 1.0 }
    }
}

pub fn clamp_scale(s: f32) -> f32 {
    if s.is_finite() { s.clamp(MIN_SCALE, MAX_SCALE) } else { 1.0 }
}

impl Camera {
    pub fn to_screen(&self, stage: Rect, p: Pos2) -> Pos2 {
        let c = stage.center();
        pos2(c.x + self.x + p.x * self.scale, c.y + self.y + p.y * self.scale)
    }
    pub fn to_canvas(&self, stage: Rect, p: Pos2) -> Pos2 {
        let c = stage.center();
        pos2((p.x - c.x - self.x) / self.scale, (p.y - c.y - self.y) / self.scale)
    }
    /// A new scale with the screen point `p` staying put.
    pub fn zoom_at(&self, stage: Rect, scale: f32, p: Pos2) -> Camera {
        let s = clamp_scale(scale);
        let c = stage.center();
        let (ox, oy) = (p.x - c.x, p.y - c.y);
        Camera { x: ox - (ox - self.x) * s / self.scale, y: oy - (oy - self.y) * s / self.scale, scale: s }
    }
    pub fn fit(rect: Rect, stage: Rect, max: f32, pad: f32) -> Camera {
        let s = clamp_scale(
            max.min((stage.width() - 2.0 * pad) / rect.width().max(1.0))
                .min((stage.height() - 2.0 * pad) / rect.height().max(1.0)),
        );
        let c = rect.center();
        Camera { x: -c.x * s, y: -c.y * s, scale: s }
    }
    pub fn lerp(&self, to: &Camera, t: f32) -> Camera {
        Camera { x: self.x + (to.x - self.x) * t, y: self.y + (to.y - self.y) * t, scale: self.scale + (to.scale - self.scale) * t }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Kind {
    Chat,
    Note,
    /// Runs commands in a folder and shows their output.
    Terminal,
    /// A web address, opened in the browser.
    Web,
}

/// How a focus shows its cards (tiles, stage, strip, wall).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FocusView {
    #[default]
    Tiles,
    Stage,
    Strip,
    Wall,
}

impl FocusView {
    pub const ALL: [FocusView; 4] = [FocusView::Tiles, FocusView::Stage, FocusView::Strip, FocusView::Wall];
    pub fn name(self) -> &'static str {
        match self {
            FocusView::Tiles => "Tiles",
            FocusView::Stage => "Stage",
            FocusView::Strip => "Strip",
            FocusView::Wall => "Wall",
        }
    }
}

/// A working set kept by name (a saved focus).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedFocus {
    pub name: String,
    pub ids: Vec<u64>,
    #[serde(default)]
    pub view: FocusView,
}

fn default_provider() -> String {
    "claude".into()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    Notice,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_zero_f(n: &f64) -> bool {
    *n == 0.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    /// Who said it, when someone else did: a person's message to a chat is "You" (talk.rs).
    /// A chat's own answers have no name here: the card's title is the name.
    #[serde(default)]
    pub from: Option<String>,
    pub role: Role,
    pub text: String,
    /// The shared message's number (talk.rs): the same on every card that got it, and in the order it
    /// was said. 0 for messages from before shared chats, which are not part of the group's conversation.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mid: u64,
    /// The group the message was said in (talk::group_key), 0 for a one-to-one message. Only a group's own
    /// messages make up its shared chat, so a member's earlier one-to-one talk stays out of it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group: u64,
}

/// A connection drawn between two chats. Links have no direction: linked chats form one group (talk.rs).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Link {
    pub from: u64,
    pub to: u64,
}

/// A message waiting to be sent (Send later).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scheduled {
    pub node: u64,
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Background {
    #[default]
    Plain,
    /// Slow drifting colour light.
    Aurora,
    /// Floating motes.
    Motes,
    /// Falling rain streaks.
    Rain,
    /// Slow layered waves.
    Waves,
    /// Drifting stars joined when they pass near each other.
    Constellation,
    /// A warm sky that slowly shifts.
    Dusk,
}

impl Background {
    pub const ALL: [Background; 7] =
        [Background::Plain, Background::Aurora, Background::Motes, Background::Rain, Background::Waves, Background::Constellation, Background::Dusk];
    pub fn name(self) -> &'static str {
        match self {
            Background::Plain => "Plain",
            Background::Aurora => "Aurora",
            Background::Motes => "Motes",
            Background::Rain => "Rain",
            Background::Waves => "Waves",
            Background::Constellation => "Constellation",
            Background::Dusk => "Dusk",
        }
    }
}

/// The mascot's styles (drawn by Drift).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MascotStyle {
    /// The Drift brand ball: the logo itself (motion.rs draws it from assets/drift-ball.png).
    #[default]
    Drift,
    Classic,
    Crystal,
    Pixel,
    Ink,
    Cloud,
    Slime,
    Flame,
    Holo,
    Clay,
}

impl MascotStyle {
    pub const ALL: [MascotStyle; 10] = [
        MascotStyle::Drift,
        MascotStyle::Classic,
        MascotStyle::Crystal,
        MascotStyle::Pixel,
        MascotStyle::Ink,
        MascotStyle::Cloud,
        MascotStyle::Slime,
        MascotStyle::Flame,
        MascotStyle::Holo,
        MascotStyle::Clay,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MascotStyle::Drift => "Drift",
            MascotStyle::Classic => "Classic",
            MascotStyle::Crystal => "Crystal",
            MascotStyle::Pixel => "Pixel",
            MascotStyle::Ink => "Ink",
            MascotStyle::Cloud => "Cloud",
            MascotStyle::Slime => "Slime",
            MascotStyle::Flame => "Flame",
            MascotStyle::Holo => "Holo",
            MascotStyle::Clay => "Clay",
        }
    }
}

/// The mascot's sizes: small, medium, large.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MascotSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl MascotSize {
    pub fn scale(self) -> f32 {
        match self {
            MascotSize::Small => 0.8,
            MascotSize::Medium => 1.0,
            MascotSize::Large => 1.25,
        }
    }
}

fn classic_skin() -> String {
    "classic".into()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    /// Sidebar row height (compact 24, comfortable 28, spacious 32).
    pub fn row(self) -> f32 {
        match self {
            Density::Compact => 24.0,
            Density::Comfortable => 28.0,
            Density::Spacious => 32.0,
        }
    }
}

fn on() -> bool {
    true
}
fn one() -> f32 {
    1.0
}
fn default_turns() -> u32 {
    6
}

/// The look's motion and feel.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Look {
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "on")]
    pub motion_focus: bool,
    #[serde(default = "on")]
    pub motion_flights: bool,
    #[serde(default = "on")]
    pub motion_menus: bool,
    #[serde(default = "on")]
    pub motion_mascot: bool,
    #[serde(default = "on")]
    pub motion_pulses: bool,
    #[serde(default = "on")]
    pub motion_background: bool,
    #[serde(default)]
    pub background: Background,
    /// The background's dimming, 0–1.3.
    #[serde(default = "one")]
    pub shade: f32,
    #[serde(default)]
    pub density: Density,
    /// Interface size 0.85–1.25.
    #[serde(default = "one")]
    pub ui: f32,
    /// Chat text size 0.85–1.3.
    #[serde(default = "one")]
    pub chat_text: f32,
    /// A whole design: "classic" or one of the skins in skins.rs.
    #[serde(default = "classic_skin")]
    pub skin: String,
    #[serde(default)]
    pub card_style: crate::theme::CardStyle,
    #[serde(default = "on")]
    pub mascot: bool,
    #[serde(default)]
    pub mascot_style: MascotStyle,
    #[serde(default)]
    pub mascot_size: MascotSize,
    /// Which mascot default the canvas was saved with (see MASCOT_VERSION): 0 = before the Drift style.
    #[serde(default)]
    pub mascot_v: u32,
}

/// The mascot defaults version. 1 = the Drift style is the default; canvases saved at 0 move to it once.
pub const MASCOT_VERSION: u32 = 1;

impl Default for Look {
    fn default() -> Self {
        Look {
            reduced_motion: false,
            motion_focus: true,
            motion_flights: true,
            motion_menus: true,
            motion_mascot: true,
            motion_pulses: true,
            motion_background: true,
            background: Background::Plain,
            shade: 1.0,
            density: Density::Comfortable,
            ui: 1.0,
            chat_text: 1.0,
            skin: classic_skin(),
            card_style: crate::theme::CardStyle::Solid,
            mascot: true,
            mascot_style: MascotStyle::Drift,
            mascot_size: MascotSize::Medium,
            mascot_v: MASCOT_VERSION,
        }
    }
}

impl Look {
    /// Is this part of the motion on? (motion=reduced turns them all off)
    pub fn moves(&self, part: bool) -> bool {
        !self.reduced_motion && part
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RunState {
    #[default]
    Idle,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub permanent: bool,
    #[serde(default)]
    pub deleted_at: Option<f64>,
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    /// Which AI this chat talks to (providers.rs ids).
    #[serde(default = "default_provider")]
    pub provider: String,
    /// The model it asks for; empty uses the AI's own default.
    #[serde(default)]
    pub model: String,
    /// A web card's address.
    #[serde(default)]
    pub url: String,
    /// A terminal card's folder.
    #[serde(default)]
    pub cwd: String,
    /// A terminal card's output so far.
    #[serde(default)]
    pub output: String,
    /// What this chat does in its group (one line, from the card's menu). Empty by default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// The agent's colour (its avatar's tint), 0xRRGGBB. None = the default purple ball.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    /// When this chat last said or heard something (Unix seconds), for the list panel's time. 0 = unknown.
    #[serde(default, skip_serializing_if = "is_zero_f")]
    pub last_at: f64,
    /// Computer use (Claude only): the agent can see the screen and use the mouse and keyboard. Off by default.
    #[serde(default)]
    pub computer_use: bool,
    #[serde(skip)]
    pub state: RunState,
    #[serde(skip)]
    pub draft: String,
    /// The answer as it comes in.
    #[serde(skip)]
    pub stream: String,
    /// The agent is asking before acting: what, and the choices (option id, label).
    #[serde(skip)]
    pub permission: Option<(String, Vec<(String, String)>)>,
    /// When it appeared (for its entrance), 0 = no entrance.
    #[serde(skip)]
    pub born: f64,
    /// How many hand-offs away from a person's message this chat's current turn is.
    #[serde(skip)]
    pub hops: u32,
    /// The task this agent is doing now (tasks.rs), 0 = none. Not saved: a restart ends the task.
    #[serde(skip)]
    pub task: u64,
    /// The person's message (shared number) this agent's current answer serves; tasks it assigns share it.
    #[serde(skip)]
    pub root: u64,
}

impl Node {
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, self.h))
    }
    pub fn new(id: u64, kind: Kind, title: &str, at: Pos2, size: Vec2) -> Self {
        Node {
            id,
            kind,
            title: title.to_string(),
            x: at.x,
            y: at.y,
            w: size.x,
            h: size.y,
            project: None,
            messages: vec![],
            text: String::new(),
            session: None,
            permanent: false,
            deleted_at: None,
            zoom: CONTENT_ZOOM_DEFAULT,
            provider: default_provider(),
            model: String::new(),
            url: String::new(),
            cwd: String::new(),
            output: String::new(),
            role: String::new(),
            color: None,
            last_at: 0.0,
            computer_use: false,
            state: RunState::Idle,
            draft: String::new(),
            stream: String::new(),
            permission: None,
            born: 0.0,
            hops: 0,
            task: 0,
            root: 0,
        }
    }
}

/// A project: a folder of its own, and the chats in it. Each one is a fresh Claude session when it starts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub color: usize,
    /// Its folder (Documents\Drift\projects\<name>); empty for projects made before folders.
    #[serde(default)]
    pub folder: String,
}

/// A group of agents that talk together, like an OpenBot channel (talk.rs routes its messages).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    /// The members' node ids (agents are chat cards).
    pub members: Vec<u64>,
    /// Answers when nobody is named with @.
    pub lead: u64,
    #[serde(default)]
    pub instructions: String,
}

/// When a workflow runs by itself.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    /// Every day at this minute of the local day (0..1440).
    Daily { minute: u32 },
    /// Every this many hours.
    Every { hours: u32 },
}

/// A saved prompt that runs on a target agent or group, optionally passed on through more agents (OpenBot's routines).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    /// Where the prompt goes first: an agent's node id, or a group's id when `target_group`.
    pub target: u64,
    #[serde(default)]
    pub target_group: bool,
    pub prompt: String,
    pub trigger: Trigger,
    /// Agents after the target, in order: each one gets the answer before it.
    #[serde(default)]
    pub steps: Vec<u64>,
    /// Each step's own prompt, in the same order as `steps`. An empty one (or a missing list, in workflows
    /// saved before steps had prompts) means "continue from the previous answer".
    #[serde(default)]
    pub step_prompts: Vec<String>,
    /// When it last ran (Unix seconds), 0 = never.
    #[serde(default)]
    pub last_run: f64,
    /// When it runs next by its trigger (Unix seconds), 0 = not scheduled.
    #[serde(default)]
    pub next_run: f64,
}

pub const PROJECT_COLORS: [u32; 6] = [0x9b8cff, 0x7fe0a7, 0x6fd3e6, 0xeba86f, 0xe08c85, 0xf0c674];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub theme: ThemeMode,
    pub accent: Accent,
    pub grid: GridStyle,
    pub claude_command: String,
    pub allow_edits: bool,
    pub sidebar_open: bool,
    /// The AI new chats start with.
    #[serde(default = "default_provider")]
    pub default_provider: String,
    /// Per-AI start command, model and base URL (keys live in keys.json).
    #[serde(default)]
    pub providers: std::collections::BTreeMap<String, crate::providers::ProviderCfg>,
    #[serde(default)]
    pub look: Look,
    /// How many times connected chats hand a message on before they stop (a person's message starts again).
    #[serde(default = "default_turns")]
    pub max_turns: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::Dark,
            accent: Accent::Blue,
            grid: GridStyle::Dots,
            claude_command: "claude".into(),
            allow_edits: false,
            sidebar_open: true,
            default_provider: default_provider(),
            providers: Default::default(),
            look: Look::default(),
            max_turns: default_turns(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub projects: Vec<Project>,
    pub camera: Option<Camera>,
    pub next_id: u64,
    #[serde(default)]
    pub trash: Vec<Node>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub saved_focuses: Vec<SavedFocus>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub scheduled: Vec<Scheduled>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub workflows: Vec<Workflow>,
    /// The tasks members of groups are given (tasks.rs), oldest first.
    #[serde(default)]
    pub tasks: Vec<crate::tasks::Task>,
    /// Shared messages a lead said while assigning work, which its final answer replaces: shown dimmed.
    #[serde(default)]
    pub superseded: Vec<u64>,
}

pub const MAIN_ID: u64 = 1;

impl Default for Doc {
    fn default() -> Self {
        let mut main = Node::new(MAIN_ID, Kind::Chat, "Assistant", pos2(120.0, 120.0), vec2(440.0, 600.0));
        main.permanent = true;
        main.zoom = 1.3; // cards/canvas.json: the composer's zoom
        main.messages.push(Message { group: 0, mid: 0,
            from: None, role: Role::Assistant,
            text: "Hi! I'm your assistant. Ask me anything, or make more chats and notes on the canvas: double-click empty space, or press Ctrl+N.".into(),
        });
        let mut welcome = Node::new(2, Kind::Note, "Welcome", pos2(592.0, 120.0), vec2(576.0, 360.0));
        welcome.zoom = 1.2; // cards/canvas.json: the welcome card's zoom
        welcome.text = "Welcome to your canvas.\n\n\
• Drag empty space to move around; Ctrl + scroll to zoom.\n\
• Double-click empty space for a new chat.\n\
• Each chat is its own AI agent with its own folder.\n\
• Select a few cards and press Focus to tile them across the screen.\n\
• Ctrl+K searches everything and runs commands.\n\
• Deleted something? Ctrl+Z, or Ctrl+K and type Restore."
            .into();
        let mut ideas = Node::new(3, Kind::Note, "Ideas", pos2(592.0, 512.0), vec2(576.0, 208.0));
        ideas.text = "Jot things down here. Notes save as you type.".into();
        Doc {
            nodes: vec![main, welcome, ideas],
            projects: vec![],
            camera: None,
            next_id: 4,
            trash: vec![],
            settings: Settings::default(),
            saved_focuses: vec![],
            links: vec![],
            scheduled: vec![],
            groups: vec![],
            workflows: vec![],
            tasks: vec![],
            superseded: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `doc` (as JSON, after `edit` changes it) to a temp file and loads it the way the app does.
    fn load_edited(name: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Doc {
        let mut v = serde_json::to_value(Doc::default()).expect("a doc is JSON");
        edit(&mut v);
        let path = std::env::temp_dir().join(format!("drift-test-{name}.json"));
        std::fs::write(&path, v.to_string()).expect("temp file");
        Doc::load(&path)
    }

    #[test]
    fn computer_use_is_off_for_old_chats_and_survives_a_save() {
        // A chat saved before the switch existed has no `computer_use` field.
        let mut old = serde_json::to_value(Node::new(7, Kind::Chat, "Old", pos2(0.0, 0.0), vec2(100.0, 100.0))).expect("a node is JSON");
        old.as_object_mut().unwrap().remove("computer_use");
        let n: Node = serde_json::from_value(old).expect("an old chat still loads");
        assert!(!n.computer_use, "off by default");
        // On: it is saved and comes back on.
        let mut on = n.clone();
        on.computer_use = true;
        let back: Node = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
        assert!(back.computer_use);
    }

    #[test]
    fn an_old_mascot_moves_to_drift_once() {
        // Saved before the Drift style: no mascot_v, and a Clay mascot the user picked.
        let doc = load_edited("old-mascot", |v| {
            let look = &mut v["settings"]["look"];
            look["mascot_style"] = serde_json::json!("Clay");
            look.as_object_mut().unwrap().remove("mascot_v");
        });
        assert_eq!(doc.settings.look.mascot_style, MascotStyle::Drift);
        assert_eq!(doc.settings.look.mascot_v, MASCOT_VERSION);
    }

    #[test]
    fn a_mascot_chosen_after_the_move_stays() {
        let doc = load_edited("new-mascot", |v| {
            v["settings"]["look"]["mascot_style"] = serde_json::json!("Clay");
        });
        assert_eq!(doc.settings.look.mascot_style, MascotStyle::Clay);
    }

    #[test]
    fn links_to_missing_or_trashed_cards_are_dropped() {
        let doc = load_edited("dead-links", |v| {
            // Node 2 (Welcome) is moved to the bin; node 1 is the assistant; 99 never existed.
            let nodes = v["nodes"].as_array_mut().unwrap();
            let mut gone = nodes.iter().find(|n| n["id"] == 2).cloned().unwrap();
            nodes.retain(|n| n["id"] != 2);
            gone["deleted_at"] = serde_json::json!(now_secs());
            v["trash"] = serde_json::json!([gone]);
            v["links"] = serde_json::json!([
                { "from": 1, "to": 2 },
                { "from": 2, "to": 1 },
                { "from": 1, "to": 99 },
                { "from": 1, "to": 3 }
            ]);
        });
        // Node 3 (Ideas) is on the canvas, so only the link 1 → 3 survives.
        assert_eq!(doc.links.len(), 1);
        assert_eq!((doc.links[0].from, doc.links[0].to), (1, 3));
    }

    #[test]
    fn an_old_canvas_loads_with_no_agents_groups_or_workflows() {
        // Saved before the Agents view: no groups, no workflows, no node colours, projects with no folder.
        let doc = load_edited("old-canvas", |v| {
            let obj = v.as_object_mut().unwrap();
            obj.remove("groups");
            obj.remove("workflows");
            for p in v["projects"].as_array_mut().unwrap() {
                p.as_object_mut().unwrap().remove("folder");
            }
            for n in v["nodes"].as_array_mut().unwrap() {
                n.as_object_mut().unwrap().remove("color");
            }
            v["projects"] = serde_json::json!([{ "name": "Old project", "color": 0 }]);
        });
        assert!(doc.groups.is_empty());
        assert!(doc.workflows.is_empty());
        assert_eq!(doc.projects.len(), 1);
        assert_eq!(doc.projects[0].name, "Old project");
        assert!(doc.projects[0].folder.is_empty());
        assert!(doc.nodes.iter().all(|n| n.color.is_none()));
        assert!(doc.nodes.iter().any(|n| n.id == MAIN_ID), "the assistant is still there");
    }
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Where the canvas is saved.
pub fn data_dir() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(p) => PathBuf::from(p).join("Drift"),
        None => home().join(".local").join("share").join("Drift"),
    }
}

/// Where the canvases other than home are saved, one file each, and their list (canvases/index.json).
pub fn boards_dir() -> PathBuf {
    data_dir().join("canvases")
}

/// Where each chat keeps its working folder.
pub fn chats_dir() -> PathBuf {
    let docs = home().join("Documents");
    if docs.is_dir() { docs.join("Drift") } else { home().join("Drift") }
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// The Windows time zone struct (GetTimeZoneInformation): only the biases are read.
#[cfg(windows)]
#[repr(C)]
struct TimeZoneInfo {
    bias: i32,
    std_name: [u16; 32],
    std_date: [u16; 8],
    std_bias: i32,
    dl_name: [u16; 32],
    dl_date: [u16; 8],
    dl_bias: i32,
}

#[cfg(windows)]
#[allow(non_snake_case)]
#[link(name = "kernel32")]
extern "system" {
    fn GetTimeZoneInformation(info: *mut TimeZoneInfo) -> u32;
}

/// How far local time is ahead of UTC, in seconds (now, with daylight saving). Used for daily workflow times.
pub fn local_offset_secs() -> f64 {
    #[cfg(windows)]
    {
        // SAFETY: the struct is plain data (all integers), zeroed, and passed by pointer for the call.
        let mut z: TimeZoneInfo = unsafe { std::mem::zeroed() };
        let code = unsafe { GetTimeZoneInformation(&mut z) };
        // Bias is UTC minus local, in minutes. Code 2 means daylight saving is in force.
        let bias = z.bias + if code == 2 { z.dl_bias } else { z.std_bias };
        -(bias as f64) * 60.0
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

/// API keys, kept apart from the canvas file (keys.json beside it).
pub fn load_keys() -> std::collections::BTreeMap<String, String> {
    std::fs::read_to_string(data_dir().join("keys.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_keys(keys: &std::collections::BTreeMap<String, String>) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(s) = serde_json::to_string_pretty(keys) {
        let _ = std::fs::write(data_dir().join("keys.json"), s);
    }
}

impl Doc {
    pub fn load(path: &PathBuf) -> Doc {
        Doc::load_file(path, true)
    }

    /// A board (a tab that is its own canvas), as saved. Unlike the home canvas it gets no Assistant
    /// chat back when it has none: a new canvas starts empty.
    pub fn load_board(path: &PathBuf) -> Doc {
        Doc::load_file(path, false)
    }

    fn load_file(path: &PathBuf, with_main: bool) -> Doc {
        let mut doc: Doc = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if with_main && !doc.nodes.iter().any(|n| n.id == MAIN_ID) {
            let d = Doc::default();
            doc.nodes.insert(0, d.nodes[0].clone());
        }
        let cutoff = now_secs() - RESTORE_DAYS * 86400.0;
        doc.trash.retain(|n| n.deleted_at.unwrap_or(0.0) > cutoff);
        doc.next_id = doc.next_id.max(doc.nodes.iter().chain(doc.trash.iter()).map(|n| n.id).max().unwrap_or(0) + 1);
        doc.tidy();
        doc
    }

    /// Fixes to a canvas as it's loaded: the mascot moves to Drift once (mascot_v 0 → 1; its other styles
    /// stay as chosen), and links to cards that are gone are dropped.
    pub fn tidy(&mut self) {
        if self.settings.look.mascot_v < MASCOT_VERSION {
            self.settings.look.mascot_style = MascotStyle::Drift;
            self.settings.look.mascot_v = MASCOT_VERSION;
        }
        self.drop_dead_links();
        // A task still going when Drift closed was interrupted: it shows as stopped, with a Retry.
        let now = now_secs();
        for t in self.tasks.iter_mut().filter(|t| matches!(t.state, crate::tasks::TaskState::Working | crate::tasks::TaskState::Queued)) {
            t.state = crate::tasks::TaskState::Stopped;
            t.result = "Interrupted: Drift closed before it finished. Retry it to run again.".into();
            t.ended = now;
        }
    }

    /// Remove the links that don't join two cards on the canvas (a deleted card's links, or old ones).
    pub fn drop_dead_links(&mut self) {
        let live: std::collections::HashSet<u64> = self.nodes.iter().map(|n| n.id).collect();
        self.links.retain(|l| l.from != l.to && live.contains(&l.from) && live.contains(&l.to));
    }
    pub fn save(&self, path: &PathBuf) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }
    pub fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn bounds(&self, ids: Option<&[u64]>) -> Option<Rect> {
        let mut r: Option<Rect> = None;
        for n in &self.nodes {
            if ids.map(|l| l.contains(&n.id)).unwrap_or(true) {
                r = Some(r.map(|a| a.union(n.rect())).unwrap_or(n.rect()));
            }
        }
        r
    }
    pub fn project_rect(&self, name: &str) -> Option<Rect> {
        let mut r: Option<Rect> = None;
        for n in self.nodes.iter().filter(|n| n.project.as_deref() == Some(name)) {
            r = Some(r.map(|a| a.union(n.rect())).unwrap_or(n.rect()));
        }
        r.map(|r| r.expand(GROUP_PAD))
    }
    /// A free spot beside `near`, so new cards don't land on others.
    pub fn free_spot(&self, near: Pos2, size: Vec2) -> Pos2 {
        let mut p = near;
        for _ in 0..40 {
            let r = Rect::from_min_size(p, size).expand(12.0);
            if !self.nodes.iter().any(|n| n.rect().intersects(r)) {
                return p;
            }
            p += vec2(36.0, 36.0);
        }
        p
    }
}
