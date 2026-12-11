#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod card;
mod computer;
mod cu_overlay;
mod cu_state;
mod focus;
mod icons;
mod model;
mod motion;
mod providers;
mod setup;
mod skins;
mod talk;
mod tasks;
mod theme;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if std::env::var_os("DRIFT_TRACE").is_some() {
        eprintln!("drift: start");
    }
    // `--ask <ai> <message>`: send one message to an AI without the window and print the answer
    // (for checking a connection; asks to act are denied).
    if let Some(i) = args.iter().position(|a| a == "--ask") {
        let provider = args.get(i + 1).cloned().unwrap_or_else(|| "claude".into());
        let prompt = args.get(i + 2).cloned().unwrap_or_else(|| "Say hello in five words.".into());
        std::process::exit(ask_once(&provider, prompt));
    }
    // Computer use (see cu_state.rs): the MCP server Claude Code starts for a chat with computer use on,
    // and a scripted look at its overlay.
    if args.iter().any(|a| a == "--computer-use-mcp") {
        let agent = args.iter().position(|a| a == "--agent").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| "Drift".into());
        std::process::exit(computer::serve(&agent));
    }
    if let Some(i) = args.iter().position(|a| a == "--cu-overlay-demo") {
        let shot = args.get(i + 1).filter(|a| !a.starts_with("--")).map(PathBuf::from);
        return cu_overlay::demo(shot);
    }
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Screenshot-only looks (--shot-theme, --shot-skin...): read once here, applied only to a --screenshot run.
    if shot.is_some() {
        let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let _ = app::SHOT_OPTS.set(app::ShotOpts {
            theme: value("--shot-theme"),
            skin: value("--shot-skin"),
            cards: value("--shot-cards"),
            reduced: value("--shot-motion").is_some_and(|v| v == "reduced"),
            select: value("--shot-select"),
            chat: args.iter().any(|a| a == "--shot-chat"),
            at_ms: value("--shot-at-ms").and_then(|v| v.parse().ok()),
            new_canvas: args.iter().any(|a| a == "--shot-new-canvas"),
            view: value("--shot-view"),
        });
    }

    // The setup wizard: Drift run as Drift-Setup.exe, or with --install / --uninstall.
    if let Some(mode) = setup::wanted(&args) {
        let title = if mode == setup::Mode::Install { "Drift Setup" } else { "Remove Drift" };
        let mut viewport = egui::ViewportBuilder::default().with_title(title).with_inner_size([860.0, 560.0]).with_resizable(false).with_icon(icons::app_icon());
        if shot.is_some() {
            viewport = viewport.with_active(false);
            #[cfg(windows)]
            {
                viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
            }
        }
        let options = eframe::NativeOptions { viewport, ..Default::default() };
        return eframe::run_native(title, options, Box::new(move |_cc| Ok(Box::new(setup::SetupApp::new(mode, shot)))));
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Drift")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([820.0, 540.0])
        // No Windows title bar: Drift's own tab bar is the handle, with its own minimise, maximise and close.
        .with_decorations(false)
        .with_icon(icons::app_icon());
    if shot.is_some() {
        // A check must never get in the way: open without focus, and on Windows behind other windows.
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Drift", options, Box::new(move |_cc| Ok(Box::new(app::DriftApp::new(shot).with_test_state()))))
}

fn ask_once(provider: &str, prompt: String) -> i32 {
    let doc = model::Doc::load(&model::data_dir().join("canvas.json"));
    let keys = model::load_keys();
    let cfg = doc.settings.providers.get(provider).cloned().unwrap_or_default();
    let folder = std::env::temp_dir().join("drift-ask");
    let ask = backend::Ask {
        node: 1,
        provider: provider.to_string(),
        key: keys.get(provider).cloned().unwrap_or_default(),
        model: cfg.model.clone(),
        cfg,
        prompt,
        history: vec![],
        session: None,
        fork: false,
        folder,
        allow_edits: false,
        system_note: None,
        computer_use: false,
        agent_name: String::new(),
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let mut workers = backend::Workers::default();
    workers.send(ask, tx, egui::Context::default());
    while let Ok(ev) = rx.recv() {
        match ev {
            backend::Event::Partial { .. } | backend::Event::Term { .. } => {}
            backend::Event::Permission { title, reply, .. } => {
                eprintln!("(denied: {title})");
                let _ = reply.send(None);
            }
            backend::Event::Done { text, session, .. } => {
                println!("{text}");
                eprintln!("(session: {})", session.unwrap_or_default());
                return 0;
            }
            backend::Event::Failed { error, .. } => {
                eprintln!("failed: {error}");
                return 1;
            }
        }
    }
    1
}
