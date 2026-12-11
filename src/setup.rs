// Drift's setup wizard: installs Drift for this Windows user (no admin needed), in
// %LOCALAPPDATA%\Programs, and brings the
// first-run steps ("Bring your agents", "Make it yours") into the same wizard.
// It is Drift itself: run as Drift-Setup.exe, or with --install / --uninstall.
use crate::model::{data_dir, Background, Doc, MascotStyle};
use crate::motion::{self, Mood};
use crate::providers::{self, PROVIDERS};
use crate::theme::{kit, Accent, CardStyle, Palette, ThemeMode};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub const APP_NAME: &str = "Drift";
pub const EXE_NAME: &str = "Drift.exe";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Drift";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Should this start be the wizard? (--install, --uninstall, or a program named like a setup)
pub fn wanted(args: &[String]) -> Option<Mode> {
    if args.iter().any(|a| a == "--uninstall") {
        return Some(Mode::Uninstall);
    }
    if args.iter().any(|a| a == "--install") {
        return Some(Mode::Install);
    }
    let stem = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase())).unwrap_or_default();
    if stem.contains("setup") || stem.contains("install") {
        return Some(Mode::Install);
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

/// Where Drift goes by default: %LOCALAPPDATA%\Programs\Drift (per user).
pub fn default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData").join("Local")).unwrap_or_else(|| PathBuf::from("."))
    });
    base.join("Programs").join(APP_NAME)
}

/// What to do.
#[derive(Clone)]
pub struct Plan {
    pub dir: PathBuf,
    /// The program to copy in (this one).
    pub source: PathBuf,
    pub desktop: bool,
    pub start_menu: bool,
    pub at_sign_in: bool,
    /// Add Drift to Windows' installed apps (so it can be removed from Settings > Apps).
    pub register: bool,
    /// Look and AI choices to save for Drift's first start: (canvas file, how to change it).
    pub settings: Option<(PathBuf, Choices)>,
}

#[derive(Clone)]
pub struct Choices {
    pub theme: ThemeMode,
    pub skin: String,
    pub mascot: MascotStyle,
    pub background: Background,
    pub default_provider: String,
    pub work_folder: String,
}

/// One step's report: its label, done or failed (with why).
pub enum Report {
    Step(usize, String),
    Done(usize),
    Failed(usize, String),
    Finished,
}

pub const INSTALL_STEPS: [&str; 6] = ["Making Drift's folder", "Copying Drift", "Saving your choices", "Adding shortcuts", "Adding Drift to installed apps", "Finishing"];

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn run(program: &str, args: &[String]) -> Result<(), String> {
    let out = quiet(&mut Command::new(program)).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() { format!("{program} failed") } else { msg })
    }
}

fn reg_add(key: &str, name: &str, kind: &str, data: &str) -> Result<(), String> {
    run("reg", &["add".into(), key.into(), "/v".into(), name.into(), "/t".into(), kind.into(), "/d".into(), data.into(), "/f".into()])
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn shortcut_folders(desktop: bool, start_menu: bool) -> Vec<&'static str> {
    let mut v = vec![];
    if desktop {
        v.push("[Environment]::GetFolderPath('Desktop')");
    }
    if start_menu {
        v.push("[Environment]::GetFolderPath('Programs')");
    }
    v
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|it| it.filter_map(|e| e.ok()).map(|e| if e.path().is_dir() { folder_size(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum())
        .unwrap_or(0)
}

/// Install, reporting each step. Steps that touch Windows (shortcuts, installed apps, sign-in) only run
/// when the plan asks for them.
pub fn install(plan: &Plan, report: &dyn Fn(Report)) -> Result<PathBuf, String> {
    let fail = |i: usize, e: String| {
        report(Report::Failed(i, e.clone()));
        e
    };
    // 1. The folder.
    report(Report::Step(0, INSTALL_STEPS[0].into()));
    std::fs::create_dir_all(&plan.dir).map_err(|e| fail(0, format!("Couldn't make {}: {e}", plan.dir.display())))?;
    report(Report::Done(0));
    // 2. The program.
    report(Report::Step(1, INSTALL_STEPS[1].into()));
    let target = plan.dir.join(EXE_NAME);
    let same = std::fs::canonicalize(&plan.source).ok() == std::fs::canonicalize(&target).ok() && target.exists();
    if !same {
        // A Drift already there and running can't be overwritten: say so plainly.
        let tmp = plan.dir.join(format!("{EXE_NAME}.new"));
        std::fs::copy(&plan.source, &tmp).map_err(|e| fail(1, format!("Couldn't copy Drift: {e}")))?;
        if target.exists() {
            if std::fs::remove_file(&target).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return Err(fail(1, "Drift is open from that folder. Close it and try again.".into()));
            }
        }
        std::fs::rename(&tmp, &target).map_err(|e| fail(1, format!("Couldn't place Drift: {e}")))?;
    }
    report(Report::Done(1));
    // 3. The choices made in the wizard, for Drift's first start.
    report(Report::Step(2, INSTALL_STEPS[2].into()));
    if let Some((path, c)) = &plan.settings {
        let mut doc = Doc::load(path);
        let s = &mut doc.settings;
        s.theme = c.theme;
        s.look.skin = c.skin.clone();
        s.look.mascot_style = c.mascot;
        s.look.background = c.background;
        s.default_provider = c.default_provider.clone();
        if !c.work_folder.trim().is_empty() {
            // The first terminal and chats start here ("What are you working on?").
            for n in doc.nodes.iter_mut() {
                if n.kind == crate::model::Kind::Terminal && n.cwd.is_empty() {
                    n.cwd = c.work_folder.trim().to_string();
                }
            }
        }
        doc.save(path);
    }
    report(Report::Done(2));
    // 4. Shortcuts (Desktop and Start menu), through Windows' own shortcut maker.
    report(Report::Step(3, INSTALL_STEPS[3].into()));
    let folders = shortcut_folders(plan.desktop, plan.start_menu);
    if !folders.is_empty() {
        let script = format!(
            "$w = New-Object -ComObject WScript.Shell; foreach ($f in @({folders})) {{ $s = $w.CreateShortcut((Join-Path $f 'Drift.lnk')); $s.TargetPath = {t}; $s.WorkingDirectory = {d}; $s.Description = 'Drift: a canvas of AI chats and notes'; $s.Save() }}",
            folders = folders.join(", "),
            t = ps_quote(&target.display().to_string()),
            d = ps_quote(&plan.dir.display().to_string()),
        );
        run("powershell", &["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script]).map_err(|e| fail(3, format!("Couldn't add the shortcuts: {e}")))?;
    }
    report(Report::Done(3));
    // 5. Installed apps (and start at sign-in).
    report(Report::Step(4, INSTALL_STEPS[4].into()));
    if plan.register {
        let exe = target.display().to_string();
        let kb = (folder_size(&plan.dir) / 1024).to_string();
        let r = (|| -> Result<(), String> {
            reg_add(UNINSTALL_KEY, "DisplayName", "REG_SZ", APP_NAME)?;
            reg_add(UNINSTALL_KEY, "DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION"))?;
            reg_add(UNINSTALL_KEY, "Publisher", "REG_SZ", APP_NAME)?;
            reg_add(UNINSTALL_KEY, "InstallLocation", "REG_SZ", &plan.dir.display().to_string())?;
            reg_add(UNINSTALL_KEY, "DisplayIcon", "REG_SZ", &exe)?;
            reg_add(UNINSTALL_KEY, "UninstallString", "REG_SZ", &format!("\"{exe}\" --uninstall"))?;
            reg_add(UNINSTALL_KEY, "NoModify", "REG_DWORD", "1")?;
            reg_add(UNINSTALL_KEY, "NoRepair", "REG_DWORD", "1")?;
            reg_add(UNINSTALL_KEY, "EstimatedSize", "REG_DWORD", &kb)?;
            Ok(())
        })();
        r.map_err(|e| fail(4, format!("Couldn't add Drift to installed apps: {e}")))?;
    }
    if plan.at_sign_in {
        reg_add(RUN_KEY, APP_NAME, "REG_SZ", &format!("\"{}\"", target.display())).map_err(|e| fail(4, format!("Couldn't set Drift to start at sign-in: {e}")))?;
    }
    report(Report::Done(4));
    report(Report::Step(5, INSTALL_STEPS[5].into()));
    report(Report::Done(5));
    report(Report::Finished);
    Ok(target)
}

pub const UNINSTALL_STEPS: [&str; 4] = ["Removing shortcuts", "Removing Drift from installed apps", "Removing your canvas and settings", "Removing Drift's folder"];

/// Where this Drift is installed (from Windows' installed-apps entry), else this program's folder.
fn installed_dir() -> PathBuf {
    let out = quiet(&mut Command::new("reg")).args(["query", UNINSTALL_KEY, "/v", "InstallLocation"]).output();
    if let Ok(o) = out {
        let text = String::from_utf8_lossy(&o.stdout);
        if let Some(line) = text.lines().find(|l| l.contains("InstallLocation")) {
            if let Some(i) = line.find("REG_SZ") {
                let p = line[i + 6..].trim();
                if !p.is_empty() {
                    return PathBuf::from(p);
                }
            }
        }
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(default_dir)
}

pub fn uninstall(remove_data: bool, report: &dyn Fn(Report)) -> Result<(), String> {
    let dir = installed_dir();
    report(Report::Step(0, UNINSTALL_STEPS[0].into()));
    let script = "foreach ($f in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) { Remove-Item -LiteralPath (Join-Path $f 'Drift.lnk') -ErrorAction SilentlyContinue }";
    let _ = run("powershell", &["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script.into()]);
    report(Report::Done(0));
    report(Report::Step(1, UNINSTALL_STEPS[1].into()));
    let _ = run("reg", &["delete".into(), UNINSTALL_KEY.into(), "/f".into()]);
    let _ = run("reg", &["delete".into(), RUN_KEY.into(), "/v".into(), APP_NAME.into(), "/f".into()]);
    report(Report::Done(1));
    report(Report::Step(2, UNINSTALL_STEPS[2].into()));
    if remove_data {
        let d = data_dir();
        if d.ends_with(APP_NAME) && d.is_dir() {
            std::fs::remove_dir_all(&d).map_err(|e| format!("Couldn't remove {}: {e}", d.display()))?;
        }
    }
    report(Report::Done(2));
    report(Report::Step(3, UNINSTALL_STEPS[3].into()));
    // The running program can't remove itself: a short-lived command removes the folder once Drift has
    // closed. Only a folder that holds Drift.exe and is named Drift is removed.
    if dir.ends_with(APP_NAME) && dir.join(EXE_NAME).is_file() {
        let line = format!("ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("cmd").raw_arg(format!("/d /c \"{line}\"")).creation_flags(0x0800_0000 | 0x0000_0008).spawn();
        }
        #[cfg(not(windows))]
        let _ = line;
    }
    report(Report::Done(3));
    report(Report::Finished);
    Ok(())
}

// ---------- the wizard window

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Welcome,
    Licence,
    Location,
    Agents,
    Look,
    Options,
    Working,
    Done,
    // Uninstall
    Remove,
}

const INSTALL_PAGES: [Page; 8] = [Page::Welcome, Page::Licence, Page::Location, Page::Agents, Page::Look, Page::Options, Page::Working, Page::Done];

pub struct SetupApp {
    mode: Mode,
    page: Page,
    page_at: f64,
    back: bool,
    agree: bool,
    dir: String,
    desktop: bool,
    start_menu: bool,
    at_sign_in: bool,
    open_after: bool,
    remove_data: bool,
    choices: Choices,
    status: Vec<(&'static str, &'static str, Result<String, String>)>,
    steps: Vec<(String, u8)>, // 0 waiting, 1 doing, 2 done, 3 failed
    error: Option<String>,
    installed: Option<PathBuf>,
    rx: Option<Receiver<(Report, Option<PathBuf>)>>,
    progress_shown: f32,
    pal: Palette,
    pal_from: Palette,
    pal_to: Palette,
    pal_at: f64,
    /// Animations on (the Motion setting in Drift's own settings, if there is one).
    motion: bool,
    frames: u64,
    shot: Option<(PathBuf, bool, Arc<AtomicBool>)>,
    now: f64,
}

impl SetupApp {
    pub fn new(mode: Mode, shot: Option<PathBuf>) -> Self {
        let choices = Choices {
            theme: ThemeMode::Dark,
            skin: "classic".into(),
            mascot: MascotStyle::Drift,
            background: Background::Aurora,
            default_provider: "claude".into(),
            work_folder: String::new(),
        };
        let pal = Palette::themed(choices.theme, Accent::Blue, &choices.skin, CardStyle::Solid);
        let status = PROVIDERS
            .iter()
            .filter(|p| matches!(p.engine, providers::Engine::Claude | providers::Engine::Codex | providers::Engine::Acp | providers::Engine::Agy) && !p.program.is_empty())
            .map(|p| (p.id, p.name, providers::status(p, &Default::default(), "")))
            .collect();
        let mut app = SetupApp {
            mode,
            page: if mode == Mode::Install { Page::Welcome } else { Page::Remove },
            page_at: 0.0,
            back: false,
            agree: false,
            dir: default_dir().display().to_string(),
            desktop: true,
            start_menu: true,
            at_sign_in: false,
            open_after: true,
            remove_data: false,
            choices,
            status,
            steps: vec![],
            error: None,
            installed: None,
            rx: None,
            progress_shown: 0.0,
            pal,
            pal_from: pal,
            pal_to: pal,
            pal_at: 0.0,
            motion: {
                let look = Doc::load(&data_dir().join("canvas.json")).settings.look;
                look.moves(look.motion_menus)
            },
            frames: 0,
            shot: shot.map(|p| (p, false, Arc::new(AtomicBool::new(false)))),
            now: 0.0,
        };
        // Pick the first AI found as the default.
        if let Some((id, _, _)) = app.status.iter().find(|s| s.2.is_ok()) {
            app.choices.default_provider = id.to_string();
        }
        // For checking a page by eye: DRIFT_SETUP_PAGE=1..7.
        if let Some(n) = std::env::var("DRIFT_SETUP_PAGE").ok().and_then(|v| v.parse::<usize>().ok()) {
            if mode == Mode::Install {
                app.page = INSTALL_PAGES[n.min(INSTALL_PAGES.len() - 1)];
                app.agree = true;
                if app.page == Page::Working || app.page == Page::Done {
                    app.steps = INSTALL_STEPS.iter().enumerate().map(|(i, s)| (s.to_string(), if app.page == Page::Done || i < 3 { 2 } else if i == 3 { 1 } else { 0 })).collect();
                    app.progress_shown = if app.page == Page::Done { 1.0 } else { 0.55 };
                }
            }
        }
        // And DRIFT_SETUP_THEME=light to see the wizard in light mode.
        if std::env::var("DRIFT_SETUP_THEME").map(|v| v == "light").unwrap_or(false) {
            app.choices.theme = ThemeMode::Light;
            app.pal = Palette::themed(app.choices.theme, Accent::Blue, &app.choices.skin, CardStyle::Solid);
            app.pal_from = app.pal;
            app.pal_to = app.pal;
        }
        app
    }

    fn go(&mut self, p: Page, back: bool) {
        self.page = p;
        self.page_at = self.now;
        self.back = back;
    }

    fn next_page(&self) -> Option<Page> {
        let i = INSTALL_PAGES.iter().position(|p| *p == self.page)?;
        INSTALL_PAGES.get(i + 1).copied()
    }

    fn prev_page(&self) -> Option<Page> {
        let i = INSTALL_PAGES.iter().position(|p| *p == self.page)?;
        if i == 0 { None } else { INSTALL_PAGES.get(i - 1).copied() }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let source = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(format!("Couldn't find this program: {e}"));
                return;
            }
        };
        let plan = Plan {
            dir: PathBuf::from(self.dir.trim()),
            source,
            desktop: self.desktop,
            start_menu: self.start_menu,
            at_sign_in: self.at_sign_in,
            register: true,
            settings: Some((data_dir().join("canvas.json"), self.choices.clone())),
        };
        self.steps = INSTALL_STEPS.iter().map(|s| (s.to_string(), 0)).collect();
        self.error = None;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let c2 = ctx.clone();
            let res = install(&plan, &move |r| {
                let _ = tx2.send((r, None));
                c2.request_repaint();
                // A beat between steps, so each one can be seen ticking off.
                std::thread::sleep(std::time::Duration::from_millis(180));
            });
            match res {
                Ok(p) => {
                    let _ = tx.send((Report::Finished, Some(p)));
                }
                Err(e) => {
                    let _ = tx.send((Report::Failed(usize::MAX, e), None));
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        self.steps = UNINSTALL_STEPS.iter().map(|s| (s.to_string(), 0)).collect();
        let remove = self.remove_data;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let c2 = ctx.clone();
            let res = uninstall(remove, &move |r| {
                let _ = tx2.send((r, None));
                c2.request_repaint();
                std::thread::sleep(std::time::Duration::from_millis(180));
            });
            if let Err(e) = res {
                let _ = tx.send((Report::Failed(usize::MAX, e), None));
            }
            ctx.request_repaint();
        });
    }

    fn take_reports(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut finished = false;
        while let Ok((r, path)) = rx.try_recv() {
            match r {
                Report::Step(i, _) => {
                    if let Some(s) = self.steps.get_mut(i) {
                        s.1 = 1;
                    }
                }
                Report::Done(i) => {
                    if let Some(s) = self.steps.get_mut(i) {
                        s.1 = 2;
                    }
                }
                Report::Failed(i, e) => {
                    if let Some(s) = self.steps.get_mut(i) {
                        s.1 = 3;
                    }
                    self.error = Some(e);
                }
                Report::Finished => {
                    if path.is_some() {
                        self.installed = path;
                    }
                    finished = true;
                }
            }
        }
        if finished && self.error.is_none() && self.mode == Mode::Install && self.installed.is_some() {
            let now = self.now;
            self.page = Page::Done;
            self.page_at = now;
        }
    }

    fn progress(&self) -> f32 {
        if self.steps.is_empty() {
            return 0.0;
        }
        let done = self.steps.iter().filter(|s| s.1 == 2).count() as f32;
        let doing = self.steps.iter().filter(|s| s.1 == 1).count() as f32 * 0.5;
        (done + doing) / self.steps.len() as f32
    }
}

fn button(ui: &mut Ui, pal: &Palette, label: &str, primary: bool, enabled: bool) -> bool {
    let kind = if primary {
        kit::Btn::Primary
    } else if label == "Cancel" {
        kit::Btn::Ghost
    } else {
        kit::Btn::Secondary
    };
    let mut clicked = false;
    ui.add_enabled_ui(enabled, |ui| {
        clicked = kit::button_sized(ui, pal, label, kind, 104.0).clicked();
    });
    clicked
}

const RAIL_W: f32 = 224.0;

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.now = now;
        self.frames += 1;
        self.take_reports();
        kit::set_motion(self.motion);
        // The wizard wears the look being picked: it cross-fades as you choose.
        let target = Palette::themed(self.choices.theme, Accent::Blue, &self.choices.skin, CardStyle::Solid);
        if target != self.pal_to {
            self.pal_from = self.pal;
            self.pal_to = target;
            self.pal_at = now;
        }
        let k = motion::progress(now, self.pal_at, motion::SLOW * 1.6, self.motion);
        self.pal = if k >= 1.0 { self.pal_to } else { self.pal_from.lerp(&self.pal_to, k) };
        let pal = self.pal;
        pal.apply(&ctx);
        let enter = motion::progress(now, self.page_at, motion::SLOW * 1.4, self.motion);
        // Repaint only while something moves: the look fading, a page sliding in, the live background and
        // mascot (standard motion), the install running, or the bar still catching up.
        let busy = !self.steps.is_empty() && self.error.is_none() && self.rx.is_some();
        if self.motion || k < 1.0 || enter < 1.0 || busy || (self.progress_shown - self.progress()).abs() > 0.002 {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }

        let full = ui.max_rect();
        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, pal.canvas);
        motion::background(&painter, full, self.choices.background, pal.accent, pal.dark, 1.0, if self.motion { now } else { 0.0 });

        // The left rail: the brand and the steps.
        let rail = Rect::from_min_size(full.min, vec2(RAIL_W, full.height()));
        painter.rect_filled(rail, 0.0, pal.chrome.gamma_multiply(0.94));
        painter.line_segment([rail.right_top(), rail.right_bottom()], Stroke::new(1.0, pal.line));
        crate::icons::brand_ball(&painter, pos2(rail.min.x + 42.0, rail.min.y + 52.0), 44.0);
        painter.text(pos2(rail.min.x + 72.0, rail.min.y + 45.0), Align2::LEFT_CENTER, "Drift", kit::semi(22.0), pal.text);
        painter.text(
            pos2(rail.min.x + 72.0, rail.min.y + 66.0),
            Align2::LEFT_CENTER,
            if self.mode == Mode::Install { format!("Setup  ·  {}", env!("CARGO_PKG_VERSION")) } else { "Uninstall".to_string() },
            kit::font(12.0),
            pal.faint,
        );
        if self.mode == Mode::Install {
            let names = ["Welcome", "Licence", "Where", "Your agents", "Make it yours", "Shortcuts", "Installing", "Done"];
            let cur = INSTALL_PAGES.iter().position(|p| *p == self.page).unwrap_or(0);
            let y0 = rail.min.y + 122.0;
            let step = 38.0;
            for (i, n) in names.iter().enumerate() {
                let c = pos2(rail.min.x + 38.0, y0 + i as f32 * step);
                if i + 1 < names.len() {
                    let lit = if i < cur { 1.0 } else { 0.0 };
                    painter.line_segment([c + vec2(0.0, 12.0), c + vec2(0.0, step - 12.0)], Stroke::new(2.0, pal.line));
                    if lit > 0.0 {
                        painter.line_segment([c + vec2(0.0, 12.0), c + vec2(0.0, step - 12.0)], Stroke::new(2.0, pal.accent));
                    }
                }
                if i < cur {
                    painter.circle_filled(c, 9.0, pal.accent);
                    crate::icons::draw(&painter, crate::icons::Icon::Check, c, 11.0, kit::on_color(pal.accent, pal.on_accent));
                } else if i == cur {
                    if self.motion {
                        motion::pulse_halo(&painter, c, 9.0, pal.accent, now, false);
                    }
                    painter.circle_filled(c, 9.0, pal.accent);
                    painter.circle_filled(c, 3.2, kit::on_color(pal.accent, pal.on_accent));
                } else {
                    painter.circle_stroke(c, 8.0, Stroke::new(1.5, pal.line));
                }
                let (col, font) = if i == cur { (pal.text, kit::semi(13.5)) } else if i < cur { (pal.muted, kit::font(13.5)) } else { (pal.faint, kit::font(13.5)) };
                painter.text(c + vec2(24.0, 0.0), Align2::LEFT_CENTER, *n, font, col);
            }
            painter.text(pos2(rail.min.x + 28.0, rail.max.y - 36.0), Align2::LEFT_CENTER, "For your user only.", kit::font(11.5), pal.faint);
            painter.text(pos2(rail.min.x + 28.0, rail.max.y - 20.0), Align2::LEFT_CENTER, "No administrator rights.", kit::font(11.5), pal.faint);
        } else {
            painter.text(pos2(rail.min.x + 28.0, rail.max.y - 36.0), Align2::LEFT_CENTER, "Your chats' folders in", kit::font(11.5), pal.faint);
            painter.text(pos2(rail.min.x + 28.0, rail.max.y - 20.0), Align2::LEFT_CENTER, "Documents are left alone.", kit::font(11.5), pal.faint);
        }

        // The page: slides in from the side it comes from and fades (glide, slow).
        let dx = (1.0 - enter) * if self.back { -40.0 } else { 40.0 };
        let content = Rect::from_min_max(pos2(rail.max.x + 44.0 + dx, full.min.y + 38.0), pos2(full.max.x - 44.0 + dx, full.max.y - 84.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(content));
        cui.set_opacity(enter);
        cui.spacing_mut().item_spacing.y = 10.0;
        kit::style_modal(&mut cui, &pal);
        self.page_ui(&mut cui, &ctx);

        // The footer: Cancel on the left; Back and Next (or Install, Open, Close) on the right.
        let foot = Rect::from_min_max(pos2(rail.max.x, full.max.y - 68.0), full.max);
        painter.rect_filled(foot, 0.0, pal.chrome.gamma_multiply(0.55));
        painter.line_segment([foot.left_top(), foot.right_top()], Stroke::new(1.0, pal.line));
        let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(32.0, 18.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        fui.spacing_mut().item_spacing.x = 10.0;
        self.footer(&mut fui, &ctx);

        // --screenshot: as Drift's main window does.
        if let Some((path, requested, done)) = &mut self.shot {
            ctx.request_repaint();
            if self.frames >= 120 && !*requested {
                *requested = true;
                let path = path.clone();
                let done = done.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.size;
                    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8);
                    done.store(true, Ordering::SeqCst);
                })));
            }
            if done.load(Ordering::SeqCst) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// A rounded panel the wizard's lists and notes sit on.
fn panel(pal: &Palette) -> egui::Frame {
    egui::Frame::new().fill(pal.raised.gamma_multiply(0.92)).stroke(Stroke::new(1.0, pal.line)).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(14, 12))
}

impl SetupApp {
    fn title(ui: &mut Ui, pal: &Palette, t: &str, sub: &str) {
        ui.label(kit::title(pal, t));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).font(kit::font(14.0)).color(pal.muted));
        }
        ui.add_space(8.0);
    }

    fn page_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal;
        match self.page {
            Page::Welcome => {
                Self::title(ui, &pal, "Welcome to Drift", "A canvas where your AI chats, notes and terminals sit side by side, and talk to each other.");
                for (icon, head, line) in [
                    (crate::icons::Icon::Chat, "Every AI, one place", "Chat with Claude, Codex, Gemini, Copilot and more, each in its own card."),
                    (crate::icons::Icon::Link, "Let them talk", "Connect chats so they talk to each other, like people round a table."),
                    (crate::icons::Icon::Focus, "Focus", "Look at a few cards at once, in tiles, a stage, a strip or a wall."),
                    (crate::icons::Icon::Appearance, "Make it yours", "14 skins, mascots, backgrounds and motion."),
                ] {
                    panel(&pal).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                            ui.painter().rect_filled(r, 10.0, pal.accent_soft);
                            crate::icons::draw(ui.painter(), icon, r.center(), 18.0, pal.accent_text);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(head).font(kit::semi(14.0)).color(pal.text));
                                ui.label(RichText::new(line).font(kit::font(13.0)).color(pal.muted));
                            });
                        });
                    });
                }
                ui.add_space(4.0);
                ui.label(kit::caption(&pal, "This takes about a minute. Drift installs for you only, without asking Windows for administrator rights."));
            }
            Page::Licence => {
                Self::title(ui, &pal, "Licence and credits", "Please read this before installing.");
                panel(&pal).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut t = String::from(
                            "Drift is provided as is, without warranty of any kind. You use it at your own risk.\n\n\
Drift runs AI tools you install yourself (Claude Code, Codex, Gemini CLI and others) and talks to AI services you choose. \
Their own terms apply to them. Keys you enter are stored on this computer only.\n\n\
Credits\n• Built with Rust, egui and eframe (MIT / Apache-2.0).\n",
                        );
                        for k in crate::skins::SKINS {
                            t.push_str(&format!("• Skin colours: {}.\n", k.credit));
                        }
                        ui.label(RichText::new(t).font(kit::font(12.5)).color(pal.text));
                    });
                });
                ui.add_space(2.0);
                kit::checkbox(ui, &pal, "agree", &mut self.agree, "I accept these terms");
            }
            Page::Location => {
                Self::title(ui, &pal, "Where should Drift go?", "Drift installs for your user account. The usual place is fine for almost everyone.");
                ui.label(kit::caption(&pal, "Folder"));
                ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)).font(FontId::monospace(12.5)));
                if kit::button(ui, &pal, "Use the usual place", kit::Btn::Secondary).clicked() {
                    self.dir = default_dir().display().to_string();
                }
                let p = PathBuf::from(self.dir.trim());
                let note = if self.dir.trim().is_empty() {
                    ("Pick a folder.".to_string(), pal.danger)
                } else if !p.is_absolute() {
                    ("Use a full path, like C:\\Users\\you\\AppData\\Local\\Programs\\Drift.".to_string(), pal.danger)
                } else if p.join(EXE_NAME).exists() {
                    ("Drift is already there: it will be updated.".to_string(), pal.accent_text)
                } else {
                    ("Drift will be put there (about 30 MB).".to_string(), pal.muted)
                };
                ui.label(RichText::new(note.0).font(kit::font(13.0)).color(note.1));
                ui.add_space(6.0);
                ui.label(kit::caption(&pal, "Your canvas and settings are kept separately, in your AppData, so updating or removing Drift keeps them."));
            }
            Page::Agents => {
                Self::title(ui, &pal, "Bring your agents", "Drift looked for AI tools on this computer. You can add more later in Settings > AI.");
                let mut chosen = self.choices.default_provider.clone();
                egui::ScrollArea::vertical().max_height(214.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (id, name, st) in &self.status {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 40.0), Sense::hover());
                        let resp = ui.interact(r, Id::unique(("agent", *id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let on = chosen == *id;
                        let h = kit::anim(ctx, Id::unique(("agent-h", *id)), resp.hovered(), 0.12);
                        let sel = kit::anim(ctx, Id::unique(("agent-s", *id)), on, 0.16);
                        let p = ui.painter();
                        p.rect_filled(r, 10.0, pal.raised.gamma_multiply(0.7 + 0.3 * h));
                        p.rect_filled(r, 10.0, pal.accent_soft.gamma_multiply(sel));
                        p.rect_stroke(r, 10.0, Stroke::new(1.0 + 0.5 * sel, if on { pal.accent_text } else { pal.line }), StrokeKind::Inside);
                        p.circle_filled(pos2(r.min.x + 20.0, r.center().y), 6.0, motion::provider_color(id));
                        p.text(pos2(r.min.x + 38.0, r.center().y), Align2::LEFT_CENTER, *name, kit::semi(14.0), pal.text);
                        let (txt, c) = match st {
                            Ok(_) => ("Found", pal.success),
                            Err(_) => ("Not installed", pal.faint),
                        };
                        let right = if on { "New chats use this" } else { txt };
                        p.text(pos2(r.max.x - 16.0, r.center().y), Align2::RIGHT_CENTER, right, kit::font(12.5), if on { pal.accent_text } else { c });
                        if resp.clicked() {
                            chosen = id.to_string();
                        }
                    }
                });
                self.choices.default_provider = chosen;
                ui.label(kit::caption(&pal, "No keys needed here. Online APIs (OpenRouter, Gemini API, OpenAI, Ollama) are set up in Settings > AI."));
                ui.label(kit::caption(&pal, "What are you working on? (optional: terminals start in this folder)"));
                ui.add(egui::TextEdit::singleline(&mut self.choices.work_folder).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)).hint_text("C:\\Users\\you\\Projects\\my-app"));
            }
            Page::Look => {
                Self::title(ui, &pal, "Make it yours", "Pick a look. The wizard wears it as you choose; change it any time in Settings.");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    kit::segmented(ui, &pal, "wiz-theme", &mut self.choices.theme, &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")]);
                    ui.label(kit::small(&pal, "Mascot"));
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let t = if self.motion { self.now } else { 0.0 };
                    for m in MascotStyle::ALL {
                        let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if self.choices.mascot == m {
                            ui.painter().rect_filled(r, 8.0, pal.accent_soft);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(r, 8.0, pal.hover);
                        }
                        motion::mascot(ui.painter(), r.center(), 9.0, &pal, t, m, Mood::Idle);
                        if resp.on_hover_text(m.name()).clicked() {
                            self.choices.mascot = m;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut options: Vec<(&str, &str)> = vec![("classic", "Classic")];
                    options.extend(crate::skins::SKINS.iter().map(|k| (k.id, k.name)));
                    for (id, name) in options {
                        let p = Palette::themed(self.choices.theme, Accent::Blue, id, CardStyle::Solid);
                        let on = self.choices.skin == id;
                        let (r, _) = ui.allocate_exact_size(vec2(88.0, 52.0), Sense::hover());
                        let resp = ui.interact(r, Id::unique(("wiz-skin", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let h = kit::anim(ctx, Id::unique(("wiz-skin-h", id)), resp.hovered(), 0.12);
                        let sel = kit::anim(ctx, Id::unique(("wiz-skin-s", id)), on, 0.16);
                        let rr = r.expand(1.0 * h);
                        let pt = ui.painter();
                        pt.rect_filled(rr, 10.0, p.canvas);
                        let card = Rect::from_min_size(rr.min + vec2(8.0, 8.0), vec2(36.0, 20.0));
                        pt.rect_filled(card, 4.0, p.app);
                        pt.rect_stroke(card, 4.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
                        pt.circle_filled(rr.min + vec2(58.0, 18.0), 5.0, p.accent);
                        pt.circle_filled(rr.min + vec2(72.0, 18.0), 5.0, p.accent_text);
                        pt.text(rr.min + vec2(8.0, 40.0), Align2::LEFT_CENTER, name, kit::semi(11.0), p.text);
                        let ring = if on { pal.accent_text } else { pal.line };
                        pt.rect_stroke(rr, 10.0, Stroke::new(1.0 + sel, ring), StrokeKind::Outside);
                        if resp.clicked() {
                            self.choices.skin = id.to_string();
                        }
                    }
                });
                ui.label(kit::caption(&pal, "Background"));
                let opts: Vec<(Background, &str)> = Background::ALL.iter().map(|b| (*b, b.name())).collect();
                kit::segmented(ui, &pal, "wiz-bg", &mut self.choices.background, &opts);
            }
            Page::Options => {
                Self::title(ui, &pal, "Shortcuts", "How would you like to open Drift?");
                kit::group_compact(ui, &pal, 44.0, |ui, g| {
                    g.row(ui, &pal, "A shortcut on the desktop", "", |ui| {
                        kit::toggle(ui, &pal, "desk", &mut self.desktop);
                    });
                    g.row(ui, &pal, "A shortcut in the Start menu", "", |ui| {
                        kit::toggle(ui, &pal, "start", &mut self.start_menu);
                    });
                    g.row(ui, &pal, "Open Drift when I sign in to Windows", "", |ui| {
                        kit::toggle(ui, &pal, "signin", &mut self.at_sign_in);
                    });
                    g.row(ui, &pal, "Open Drift when setup finishes", "", |ui| {
                        kit::toggle(ui, &pal, "after", &mut self.open_after);
                    });
                });
                ui.add_space(6.0);
                panel(&pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(RichText::new("Ready to install").font(kit::semi(13.5)).color(pal.text));
                    ui.label(kit::small(&pal, format!("Folder: {}", self.dir.trim())));
                    ui.label(kit::small(
                        &pal,
                        format!(
                            "New chats use {} · Look: {} {} · Mascot: {} · Background: {}",
                            providers::def(&self.choices.default_provider).name,
                            if self.choices.skin == "classic" { "Classic" } else { crate::skins::SKINS.iter().find(|k| k.id == self.choices.skin).map(|k| k.name).unwrap_or("Classic") },
                            if self.choices.theme == ThemeMode::Dark { "dark" } else { "light" },
                            self.choices.mascot.name(),
                            self.choices.background.name()
                        ),
                    ));
                    ui.label(kit::caption(&pal, "Drift will also appear in Windows Settings > Apps, where you can remove it."));
                });
            }
            Page::Working | Page::Remove if !self.steps.is_empty() => {
                let installing = self.mode == Mode::Install;
                Self::title(ui, &pal, if installing { "Installing Drift" } else { "Removing Drift" }, if self.error.is_some() { "Something went wrong." } else { "This only takes a moment." });
                self.progress_ui(ui, ctx);
            }
            Page::Working => {
                Self::title(ui, &pal, "Installing Drift", "");
            }
            Page::Done => {
                Self::title(ui, &pal, "Drift is installed", "Everything's ready.");
                let t = if self.motion { self.now } else { 0.0 };
                // A little celebration: sparks round the mascot, once in a while.
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
                let c = r.center();
                motion::mascot(ui.painter(), c, 34.0, &pal, t, self.choices.mascot, Mood::Waiting);
                if self.motion {
                    motion::sparks(ui.painter(), c, (t - self.page_at) % 1.6, pal.accent, pal.accent_text);
                }
                if let Some(p) = &self.installed {
                    ui.label(kit::small(&pal, format!("Installed in {}", p.parent().map(|d| d.display().to_string()).unwrap_or_default())));
                }
                panel(&pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Tip: right-click the canvas > Add node > \"Three AIs talking\" to watch your agents talk to each other.").font(kit::font(13.0)).color(pal.text));
                });
            }
            Page::Remove => {
                Self::title(ui, &pal, "Remove Drift?", "This removes Drift, its shortcuts and its entry in installed apps.");
                panel(&pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    kit::checkbox(ui, &pal, "rm-data", &mut self.remove_data, "Also remove my canvas, chats' history and settings");
                });
                ui.label(kit::caption(&pal, "Chat folders in Documents\\Drift are left alone either way."));
            }
        }
    }

    fn progress_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal;
        // The bar eases toward where the steps say it is, with a light sweeping across it.
        let target = self.progress();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        if self.motion {
            self.progress_shown += (target - self.progress_shown) * (1.0 - (-dt / 0.12).exp());
        } else {
            self.progress_shown = target;
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
        ui.painter().rect_filled(r, 6.0, pal.track);
        let w = (r.width() * self.progress_shown.clamp(0.0, 1.0)).max(if self.progress_shown > 0.0 { 12.0 } else { 0.0 });
        let filled = Rect::from_min_size(r.min, vec2(w, r.height()));
        let bar = if self.error.is_some() { pal.danger } else { pal.accent };
        ui.painter().rect_filled(filled, 6.0, bar);
        if self.error.is_none() && self.progress_shown < 0.999 && self.motion {
            let sweep = ((self.now * 0.8) % 1.0) as f32;
            let x = filled.min.x + filled.width() * sweep;
            let shine = Rect::from_center_size(pos2(x, r.center().y), vec2(48.0, r.height())).intersect(filled);
            ui.painter().rect_filled(shine, 6.0, Color32::from_white_alpha(46));
        }
        ui.horizontal(|ui| {
            ui.label(kit::caption(&pal, if self.error.is_some() { "Stopped" } else if self.progress_shown >= 0.999 { "Done" } else { "Working…" }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(kit::caption(&pal, format!("{:.0}%", self.progress_shown.clamp(0.0, 1.0) * 100.0)));
            });
        });
        ui.add_space(2.0);
        panel(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 9.0;
            for (label, state) in self.steps.clone() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (c, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    let cc = c.center();
                    match state {
                        2 => {
                            ui.painter().circle_filled(cc, 9.0, pal.success);
                            crate::icons::draw(ui.painter(), crate::icons::Icon::Check, cc, 11.0, kit::on_color(pal.success, pal.chrome));
                        }
                        1 => {
                            let a = if self.motion { (self.now * 5.0) as f32 } else { 0.0 };
                            ui.painter().circle_stroke(cc, 7.5, Stroke::new(1.5, pal.line));
                            let pts: Vec<_> = (0..12).map(|i| cc + vec2((a + i as f32 * 0.14).cos(), (a + i as f32 * 0.14).sin()) * 7.5).collect();
                            ui.painter().add(egui::Shape::line(pts, Stroke::new(2.2, pal.accent_text)));
                        }
                        3 => {
                            ui.painter().circle_filled(cc, 9.0, pal.danger);
                            crate::icons::draw(ui.painter(), crate::icons::Icon::Close, cc, 10.0, Color32::WHITE);
                        }
                        _ => {
                            ui.painter().circle_stroke(cc, 7.5, Stroke::new(1.5, pal.line));
                        }
                    }
                    ui.label(RichText::new(label).font(kit::font(13.5)).color(if state == 0 { pal.faint } else { pal.text }));
                });
            }
        });
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).font(kit::font(12.5)).color(pal.danger));
        }
    }

    fn footer(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal;
        match (self.mode, self.page) {
            (Mode::Install, Page::Done) => {
                if button(ui, &pal, if self.open_after { "Open Drift" } else { "Close" }, true, true) {
                    if self.open_after {
                        if let Some(p) = &self.installed {
                            let mut c = Command::new(p);
                            if let Some(d) = p.parent() {
                                c.current_dir(d);
                            }
                            let _ = c.spawn();
                        }
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            (Mode::Install, Page::Working) => {
                let failed = self.error.is_some();
                if failed {
                    if button(ui, &pal, "Try again", true, true) {
                        self.start_install(ctx);
                    }
                    if button(ui, &pal, "Back", false, true) {
                        self.rx = None;
                        self.steps.clear();
                        self.go(Page::Options, true);
                    }
                } else {
                    let _ = button(ui, &pal, "Installing…", true, false);
                }
            }
            (Mode::Install, page) => {
                let ok = match page {
                    Page::Licence => self.agree,
                    Page::Location => {
                        let p = PathBuf::from(self.dir.trim());
                        !self.dir.trim().is_empty() && p.is_absolute()
                    }
                    _ => true,
                };
                let label = if page == Page::Options { "Install" } else { "Next" };
                if button(ui, &pal, label, true, ok) {
                    if page == Page::Options {
                        self.go(Page::Working, false);
                        self.start_install(ctx);
                    } else if let Some(n) = self.next_page() {
                        self.go(n, false);
                    }
                }
                if let Some(p) = self.prev_page() {
                    if button(ui, &pal, "Back", false, true) {
                        self.go(p, true);
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if button(ui, &pal, "Cancel", false, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
            (Mode::Uninstall, _) => {
                let finished = !self.steps.is_empty() && self.steps.iter().all(|s| s.1 == 2);
                if finished || self.error.is_some() {
                    if button(ui, &pal, "Close", true, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if self.steps.is_empty() {
                    if kit::button_sized(ui, &pal, "Remove", kit::Btn::Danger, 104.0).clicked() {
                        self.start_uninstall(ctx);
                    }
                    if button(ui, &pal, "Cancel", false, true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    let _ = button(ui, &pal, "Removing…", true, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_a_copy_into_a_folder() {
        let base = std::env::temp_dir().join(format!("drift-setup-test-{}", std::process::id()));
        let dir = base.join("Drift");
        let src = base.join("source.exe");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&src, b"not really a program").unwrap();
        let plan = Plan { dir: dir.clone(), source: src.clone(), desktop: false, start_menu: false, at_sign_in: false, register: false, settings: None };
        let seen = std::cell::RefCell::new(vec![]);
        let out = install(&plan, &|r| {
            if let Report::Done(i) = r {
                seen.borrow_mut().push(i);
            }
        })
        .unwrap();
        assert_eq!(out, dir.join(EXE_NAME));
        assert_eq!(std::fs::read(&out).unwrap(), b"not really a program");
        assert_eq!(*seen.borrow(), vec![0, 1, 2, 3, 4, 5]);
        // A second run updates it in place.
        std::fs::write(&src, b"newer").unwrap();
        install(&plan, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"newer");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_usual_place_is_per_user() {
        let d = default_dir();
        assert!(d.ends_with(std::path::Path::new("Programs").join("Drift")));
    }
}
