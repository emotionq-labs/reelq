# Plan

**English** · [한국어](PLAN.ko.md)

- **Why**: LTX lists an official MCP server (`https://app.ltx.io/mcp`), but on 2026-12-26 it answered HTTP 405 to MCP
  requests, and no official CLI was found. The REST API is public and documented.
- **Scope**: every V2 operation: generation, editing, post-production, translation. LTX Studio projects, storyboards and
  the credit balance are not in the API.
- **Decisions**: Rust, like masterq and lyricq. Always show the cost and ask; `--yes` for scripts. Local repository first,
  ready to be published.
- **Out of scope for now**: GUI, an MCP server of its own, other video models.
