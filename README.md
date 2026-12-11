<p align="center">
  <img src="assets/drift-icon-256.png" width="96" alt="Drift logo">
</p>

<h1 align="center">Drift</h1>

<p align="center">
  A canvas for your AI chats. Lay them out as cards, let agents work together, and run workflows.<br>
  A native Windows app written in Rust.
</p>

<p align="center">
  <a href="../../releases/latest"><b>Download for Windows</b></a>
</p>

![Drift canvas](docs/screenshots/canvas.png)

## What it does

- **Infinite canvas:** every chat and note is a card. Drag the empty space to move around, Ctrl + scroll to zoom, and double-click to start a new chat.
- **Each chat is its own agent:** every chat has its own working folder and remembers its history.
- **Many AI providers:** Claude Code, Codex, Gemini CLI, Copilot CLI, OpenCode, Grok, Antigravity, Junie, Hermes and any ACP agent, plus Ollama, OpenRouter, the OpenAI and Gemini APIs, or any OpenAI-compatible API (LM Studio, vLLM, Groq, DeepSeek and others).
- **Agents and groups:** name your agents, give them roles, and put them in groups. A lead agent can hand tasks to the others, and you can follow each task in the Tasks panel. Answers are tinted with each model's colour.
- **Workflows:** set up the steps once (a trigger, then agents or models passing results along) and let them run once or on a schedule.
- **Projects:** group cards in a frame with their own shared folder.
- **Computer use (Claude):** turn it on per chat and Claude can see your screen, click and type. Glowing edge lights and a status pill show while it works. **Press Esc at any time to stop it.**
- **Focus mode:** select a few cards and press Focus to tile them across the screen.
- **Ctrl+K:** search everything and run commands. Deleted something? Press Ctrl+Z, or open Recently deleted.
- **Dark and light themes**, with a choice of mascot styles.

| Workflows | Computer use |
| --- | --- |
| ![Workflows](docs/screenshots/workflows.png) | ![Computer use](docs/screenshots/computer-use.png) |

![Light theme](docs/screenshots/canvas-light.png)

## Install

1. Download **Drift-Setup.exe** from the [latest release](../../releases/latest).
2. Run it and follow the setup. Drift installs for your user only (in `%LOCALAPPDATA%\Programs\Drift`), so it needs no administrator rights. You choose whether it adds Start menu and desktop shortcuts.
3. Windows may show "Windows protected your PC" because the app isn't code-signed yet. Click **More info**, then **Run anyway**.

Prefer no installer? Download **Drift.exe** from the same release and run it from any folder.

To remove Drift, use **Settings > Apps > Installed apps > Drift > Uninstall**.

### You'll also need an AI provider

Drift talks to AI through tools you already have. Set up at least one, then pick it in Drift's settings:

| Provider | How to set it up |
| --- | --- |
| Claude | Install [Claude Code](https://claude.com/claude-code) and sign in once in a terminal. |
| Codex | `npm install -g @openai/codex`, then run `codex` once to sign in. |
| Gemini | `npm install -g @google/gemini-cli`, then run `gemini` once to sign in. |
| Ollama (local, free) | Install [Ollama](https://ollama.com), then `ollama pull llama3.2`. |
| OpenRouter, OpenAI, Gemini API | Paste an API key in Drift's settings. |

Computer use currently works with Claude only.

## Where your data lives

Everything stays on your computer:

- Canvas, agents and settings: `%APPDATA%\Drift`
- Chat and project folders: `Documents\Drift`

Drift has no account, no server and no telemetry. Your messages go only to the AI provider you choose.

## Build from source

You need [Rust](https://rustup.rs) on Windows x64. The repo pins the GNU toolchain (`rust-toolchain.toml`), so you don't need the Microsoft C++ build tools; rustup installs the right toolchain on the first build.

```powershell
git clone https://github.com/mayarakwad/Drift.git
cd Drift
cargo build --release
```

The app is at `target\release\drift.exe`. To make the installer, copy it as `Drift-Setup.exe`: Drift starts its setup wizard when its file name looks like a setup program (or with `--install`).

Run the tests:

```powershell
cargo test
```

### Project layout

| Path | What's in it |
| --- | --- |
| `src/main.rs` | Start-up and command-line options |
| `src/app.rs`, `src/app/` | The window: canvas, sidebar, agents, workflows, tasks |
| `src/card.rs` | Chat and note cards |
| `src/backend.rs`, `src/providers.rs` | Talking to the AI providers |
| `src/tasks.rs`, `src/talk.rs` | Tasks and hand-offs between agents |
| `src/computer.rs`, `src/cu_overlay.rs` | Computer use and its on-screen overlay |
| `src/setup.rs` | The install and uninstall wizard |
| `src/theme.rs`, `src/skins.rs` | Colours, themes and mascot styles |
| `vendor/windows-link` | A small patch so the GNU toolchain can link |

## Status

Drift is an early release (0.1.0) and Windows only. See the [changelog](CHANGELOG.md) for what's in each version.

## License

[MIT](LICENSE)
