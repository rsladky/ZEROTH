# ZEROTH Roadmap

A learning sandbox for Rust + LLM provider APIs. The destination isn't a product; it's a working agent loop I built from scratch, one capability at a time.

## Current state
- Single-shot CLI: `zeroth --provider groq --prompt "..."` → response → exit
- Four providers behind a `Provider` trait: Anthropic, OpenAI, Groq, Grok
- `Conversation` struct exists but unused; `rustyline` imported but no REPL

## Phase 1 — Make it a real chat (foundation)
Goal: turn the one-shot CLI into a live REPL that maintains history.
- Wire `rustyline` into `main.rs` and drive the existing `Conversation`
- `/exit`, `/clear`, `/system <prompt>` slash commands
- Pretty-print assistant turns; distinguish system / user / assistant
- Pick provider/model from CLI flags, allow `/model <name>` at runtime

## Phase 2 — Streaming
Goal: tokens render as they arrive; the REPL feels alive.
- Add a `stream_message` method to the `Provider` trait (returns a stream)
- Implement SSE parsing for Anthropic (`/v1/messages` with `stream: true`)
- Implement SSE parsing for OpenAI-compatible (`/chat/completions` stream)
- Graceful Ctrl-C mid-stream

## Phase 3 — Tool use (the headline feature)
Goal: the model can call local tools and act on results.
- Define a `Tool` trait: `name`, `description`, `input_schema`, `async fn run`
- Built-in tools to start: `read_file`, `write_file`, `list_dir`, `run_command`
- Per-provider tool wire format:
  - Anthropic: `tools` field on `/v1/messages` + `tool_use` / `tool_result` blocks
  - OpenAI-compatible: `tools` + `tool_calls` on chat completions
- Agent loop: send → if `tool_use`, run tool, append `tool_result`, loop until plain assistant turn
- Per-call confirmation prompt for destructive tools (write, run)
- Display tool calls/results inline in the REPL

## Phase 4 — Persistence & sessions
Goal: conversations survive across runs; replay and branch them.
- Save conversations to `~/.zeroth/sessions/<id>.json`
- `zeroth resume <id>`, `zeroth list`
- Export to markdown

## Phase 5 — Provider polish
Goal: the provider layer becomes the strongest part of the codebase.
- Retries with backoff on 429 / 5xx
- Token usage tracking + cost estimation per provider
- `zeroth models` to list available models per provider
- Config file (`~/.zeroth/config.toml`) for defaults, profiles, per-provider overrides

## Phase 6 — Testing & hardening
Goal: enough tests that refactors are safe.
- Unit tests for `Conversation` and message serialization
- Provider request/response golden tests using recorded fixtures (`wiremock` or similar)
- Integration test for the agent loop with a mock provider that emits tool calls
- CI on GitHub Actions

## Phase 7 — Experiments (open-ended)
Pick from, as curiosity strikes:
- Multi-agent: spawn sub-agents with their own tool sets
- MCP client: speak Model Context Protocol to external tool servers
- Prompt caching (Anthropic) — measure hit rate
- Extended thinking / reasoning blocks
- Vision (image inputs)
- Local model via Ollama provider
- TUI (ratatui) instead of plain REPL

## Non-goals
- Not a product. No release cadence, no users to support.
- Not a Claude Code clone — borrow ideas, don't chase parity.
- No Windows-specific work unless I'm on Windows that day.
