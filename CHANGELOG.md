# Changelog

## Unreleased

### Fixed

- Computer use: dragging now glides from the start point to the end point in small steps, and the on-screen cursor follows it.
- Computer use: typing is faster, and Esc now stops it partway through a long text.

## 0.1.0 (2026-12-11)

First release.

### Added

- Infinite canvas of chat and note cards, with zoom, Focus mode, Ctrl+K search and Recently deleted.
- Many AI providers: Claude Code, Codex, Gemini CLI, Copilot CLI, OpenCode, Grok, Antigravity, Junie, Hermes, any ACP agent, Ollama, OpenRouter, OpenAI and Gemini APIs, and any OpenAI-compatible API.
- Agents view: named agents, groups with a lead that hands tasks to others, a Tasks panel, and answers tinted by each model's colour.
- Workflows with an animated start screen: a trigger, then steps that pass their results along.
- Projects with their own shared folder.
- Computer use for Claude chats (off by default), with glowing edge lights, a status pill and Esc to stop.
- New tab page, dark and light themes, and mascot styles.
- Setup wizard (`Drift-Setup.exe`) that installs per user, plus a portable `Drift.exe`.

### Known limits

- Windows x64 only.
- The app isn't code-signed yet, so Windows SmartScreen may warn on first run.
- Computer use: dragging jumps straight to the end point, typing is slow, and Windows doesn't allow input into apps running as administrator.
