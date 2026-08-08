# CLAUDE.md

@AGENTS.md

> Record project knowledge in `AGENTS.md`, not here. This file holds only
> Claude-Code-only context (Standard §5.7).

## Skills to load

- `spacecraft-standard-constitution` — the Steelbore Standard: licensing, posture, REUSE, time/unit policy.
- `microsoft-rust-guidelines` — required before writing or modifying any Rust.
- `spacecraft-cli-standard` — structural CLI Standard rules for future CLI-surface work.
- `spacecraft-agentic-cli` — agent-facing UX and context-file guidance.
- `spacecraft-cli-preference` — preferred command-line tools (`rg`, `fd`, `bat`, `jaq`).
- `spacecraft-cli-shell` — shell syntax and portability checks for snippets and scripts.
- `spacecraft-missing-pkg` — when a needed tool is missing; prefer ephemeral Nix/Guix runners.

## MCP servers expected

None. No project-specific MCP server is implemented — do not assume `copy mcp`,
`copy schema`, or `copy describe` exists unless implementing CLI Standard work
explicitly.
