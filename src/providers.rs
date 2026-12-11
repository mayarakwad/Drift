// The AIs a chat can talk to:
// Claude, Codex through its app server, Antigravity through its
// stream-json CLI, and Grok, Copilot, OpenCode, Hermes, Junie and a user's own agent over ACP (the Agent
// Client Protocol: JSON-RPC over stdio), plus OpenRouter, Ollama and OpenAI-compatible APIs. Start
// commands are in the table below.
// Gemini is the person's ask: the Gemini CLI over ACP, and the Gemini API through its OpenAI-compatible door.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// `claude -p --output-format json`, resumed by session id.
    Claude,
    /// `codex exec --json`, resumed with `codex exec resume <thread id>`.
    Codex,
    /// Antigravity's `--input-format stream-json --output-format stream-json`, one process a chat.
    Agy,
    /// An ACP agent over stdio, one process and session a chat.
    Acp,
    /// An OpenAI-compatible chat completions API (key, base URL, model).
    OpenAi,
    /// A local Ollama server (/api/chat).
    Ollama,
}

pub struct ProviderDef {
    pub id: &'static str,
    pub name: &'static str,
    pub engine: Engine,
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub needs_key: bool,
    pub base_url: &'static str,
    pub default_model: &'static str,
    /// How to get it, shown when it's missing.
    pub get_it: &'static str,
}

pub const PROVIDERS: &[ProviderDef] = &[
    ProviderDef { id: "claude", name: "Claude", engine: Engine::Claude, program: "claude", args: &[], needs_key: false, base_url: "", default_model: "", get_it: "Install Claude Code (claude.com/claude-code) and sign in once in a terminal." },
    ProviderDef { id: "codex", name: "Codex", engine: Engine::Codex, program: "codex", args: &[], needs_key: false, base_url: "", default_model: "", get_it: "Install the Codex CLI (npm install -g @openai/codex) and run `codex` once to sign in." },
    ProviderDef { id: "gemini", name: "Gemini", engine: Engine::Acp, program: "gemini", args: &["--experimental-acp"], needs_key: false, base_url: "", default_model: "", get_it: "Install the Gemini CLI (npm install -g @google/gemini-cli) and run `gemini` once to sign in." },
    ProviderDef { id: "antigravity", name: "Antigravity", engine: Engine::Agy, program: "agy", args: &[], needs_key: false, base_url: "", default_model: "", get_it: "Install Google Antigravity's CLI (agy) and sign in once." },
    ProviderDef { id: "grok", name: "Grok", engine: Engine::Acp, program: "grok", args: &["agent", "--no-leader", "stdio"], needs_key: false, base_url: "", default_model: "", get_it: "Install the Grok CLI and sign in once." },
    ProviderDef { id: "copilot", name: "Copilot", engine: Engine::Acp, program: "copilot", args: &["--acp"], needs_key: false, base_url: "", default_model: "", get_it: "Install GitHub Copilot CLI and run `copilot` once to sign in." },
    ProviderDef { id: "opencode", name: "OpenCode", engine: Engine::Acp, program: "opencode", args: &["acp"], needs_key: false, base_url: "", default_model: "", get_it: "Install OpenCode (opencode.ai) and set up a provider in it." },
    ProviderDef { id: "hermes", name: "Hermes", engine: Engine::Acp, program: "hermes", args: &["acp"], needs_key: false, base_url: "", default_model: "", get_it: "Install the Hermes agent and sign in once." },
    ProviderDef { id: "junie", name: "Junie", engine: Engine::Acp, program: "junie", args: &["--acp", "true"], needs_key: false, base_url: "", default_model: "", get_it: "Install JetBrains Junie's CLI and sign in once." },
    ProviderDef { id: "ollama", name: "Ollama", engine: Engine::Ollama, program: "", args: &[], needs_key: false, base_url: "http://localhost:11434", default_model: "llama3.2", get_it: "Install Ollama (ollama.com), then `ollama pull llama3.2` (or set another model here)." },
    ProviderDef { id: "openrouter", name: "OpenRouter", engine: Engine::OpenAi, program: "", args: &[], needs_key: true, base_url: "https://openrouter.ai/api/v1", default_model: "openrouter/auto", get_it: "Paste an OpenRouter key (openrouter.ai/keys)." },
    ProviderDef { id: "gemini-api", name: "Gemini API", engine: Engine::OpenAi, program: "", args: &[], needs_key: true, base_url: "https://generativelanguage.googleapis.com/v1beta/openai", default_model: "gemini-2.5-flash", get_it: "Paste a Gemini API key (aistudio.google.com/apikey)." },
    ProviderDef { id: "openai", name: "OpenAI API", engine: Engine::OpenAi, program: "", args: &[], needs_key: true, base_url: "https://api.openai.com/v1", default_model: "gpt-4.1-mini", get_it: "Paste an OpenAI API key (platform.openai.com/api-keys)." },
    ProviderDef { id: "custom", name: "Custom API", engine: Engine::OpenAi, program: "", args: &[], needs_key: false, base_url: "", default_model: "", get_it: "Set the base URL of any OpenAI-compatible API (LM Studio, vLLM, Groq, DeepSeek...), a model and, if it needs one, a key." },
    ProviderDef { id: "acp", name: "My ACP agent", engine: Engine::Acp, program: "", args: &[], needs_key: false, base_url: "", default_model: "", get_it: "Set the command that starts your agent in ACP mode." },
];

pub fn def(id: &str) -> &'static ProviderDef {
    PROVIDERS.iter().find(|p| p.id == id).unwrap_or(&PROVIDERS[0])
}

/// What the person set for one AI (keys are kept apart, in keys.json).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProviderCfg {
    /// A whole start command (program and arguments) instead of the usual one; empty keeps it.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub base_url: String,
}

/// Split a command line on spaces, keeping "quoted parts" together.
pub fn split_command(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for ch in s.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The program and arguments that start this AI, with the person's override.
pub fn start_command(d: &ProviderDef, cfg: &ProviderCfg) -> Option<(String, Vec<String>)> {
    let over = split_command(cfg.command.trim());
    if let Some((p, rest)) = over.split_first() {
        return Some((p.clone(), rest.to_vec()));
    }
    if d.program.is_empty() {
        return None;
    }
    Some((d.program.to_string(), d.args.iter().map(|a| a.to_string()).collect()))
}

/// Find a program the way a terminal would: a path as given, else each PATH folder with Windows'
/// program endings (.exe, .cmd, .bat, .com).
pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let p = Path::new(name);
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat", ".com"] } else { &[""] };
    if p.components().count() > 1 || p.is_absolute() {
        for e in exts {
            let c = PathBuf::from(format!("{name}{e}"));
            if c.is_file() {
                return Some(c);
            }
        }
        return None;
    }
    let path = std::env::var_os("PATH")?;
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // Where these CLIs often land without being on PATH.
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join("AppData").join("Roaming").join("npm"));
    }
    for d in dirs {
        for e in exts {
            if cfg!(windows) && e.is_empty() {
                continue;
            }
            let c = d.join(format!("{name}{e}"));
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

fn quote(a: &str) -> String {
    if a.is_empty() || a.contains(' ') || a.contains('\t') {
        format!("\"{}\"", a.replace('"', ""))
    } else {
        a.to_string()
    }
}

/// A command for a found program. npm installs CLIs as .cmd launchers, which Windows only runs
/// through the command prompt (cmd.exe /d /s /c).
pub fn command(program: &Path, args: &[String]) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let ext = program.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let mut cmd = if ext == "cmd" || ext == "bat" {
            let shell = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into());
            let mut c = Command::new(shell);
            let line: Vec<String> = args.iter().map(|a| quote(a)).collect();
            c.raw_arg(format!("/d /s /c \"\"{}\" {}\"", program.display(), line.join(" ")));
            c
        } else {
            let mut c = Command::new(program);
            c.args(args);
            c
        };
        cmd.creation_flags(0x0800_0000); // no console window
        cmd
    }
    #[cfg(not(windows))]
    {
        let _ = quote;
        let mut c = Command::new(program);
        c.args(args);
        c
    }
}

/// Is this AI ready to use? (found / has its key / has what it needs)
pub fn status(d: &ProviderDef, cfg: &ProviderCfg, key: &str) -> Result<String, String> {
    match d.engine {
        Engine::OpenAi => {
            let url = if cfg.base_url.trim().is_empty() { d.base_url } else { cfg.base_url.trim() };
            if url.is_empty() {
                return Err("Needs a base URL".into());
            }
            if d.needs_key && key.trim().is_empty() {
                return Err("Needs a key".into());
            }
            let model = if cfg.model.trim().is_empty() { d.default_model } else { cfg.model.trim() };
            if model.is_empty() {
                return Err("Needs a model".into());
            }
            Ok(format!("Ready · {model}"))
        }
        Engine::Ollama => Ok(format!("Uses {} (start Ollama first)", if cfg.base_url.trim().is_empty() { d.base_url } else { cfg.base_url.trim() })),
        _ => match start_command(d, cfg) {
            None => Err("Needs a start command".into()),
            Some((p, _)) => match find_program(&p) {
                Some(path) => Ok(format!("Found · {}", path.display())),
                None => Err(format!("Not found: {p}")),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_commands() {
        assert_eq!(split_command(r#"C:\x\agent.exe --acp "a b""#), vec![r"C:\x\agent.exe", "--acp", "a b"]);
        assert!(split_command("  ").is_empty());
    }

    #[test]
    fn override_wins() {
        let d = def("gemini");
        let cfg = ProviderCfg { command: "gemini --acp".into(), ..Default::default() };
        assert_eq!(start_command(d, &cfg), Some(("gemini".into(), vec!["--acp".into()])));
        assert_eq!(start_command(d, &ProviderCfg::default()), Some(("gemini".into(), vec!["--experimental-acp".into()])));
    }
}
