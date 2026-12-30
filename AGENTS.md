<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# AGENTS.md — copy

The only agent context file in this repository (Standard §5.7). Never add a
`CLAUDE.md`: it would stop Claude Code from reading this file.

## Project Identity

`copy` is a Linux-first Rust 2024 CLI that replaces `cp` with parallel copying,
resume support, reflinks, symlink/hardlink modes, and configurable preservation
behavior. The crate also ships a sibling `move` binary (a `mv` replacement) that
reuses the copy engine: it renames in place when possible and otherwise copies
then removes the source. It is a Spacecraft Software-maintained fork of upstream
`cpx`; upstream MIT attribution is preserved in `LICENSES/MIT.txt`, and fork
modifications are distributed under GPL-3.0-or-later.

Assurance **Category A** (Standard §19): a failure can destroy a user's files.
Record every departure from the Standard in `COMPLIANCE.md`, with a reason and a
date.

## Build, Test, Lint

- Build: `cargo build`
- Release build: `cargo build --release`
- Test: `cargo test`
- Integration tests only: `cargo test --test intergration`
- One test by name: `cargo test test_copy_single_file`
- Release-build tests, with overflow checks on: `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release`
- Planner, overwrite or move code changed: also `cargo test --release --test exhaustive -- --ignored` (six minutes, every pair of options)
- Fuzzing of the text parsers, for a minute: `RUSTC_BOOTSTRAP=1 cargo fuzz run -s none text -- -max_total_time=60`
- Budgets, on a quiet machine: `cargo bench --bench budgets`
- Manual: `nix-shell -p gnumake --run make`; it has to build without a warning. After changing `doc/requirements.toml`, `make requirements`
- GNU suite: `cargo build --release && PATH=$PWD/target/release:$PATH tests/gnu/run.sh`
- Dependency audit: `cargo audit` and `cargo deny check`
- Line endings, must print nothing: `git ls-files --eol | grep -E '^i/(crlf|mixed)'`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format check: `cargo fmt --check`
- REUSE compliance: `nix-shell -p reuse --run "reuse lint"`
- Optional SELinux feature build: `cargo build --features selinux-support` after installing libselinux development headers that provide `selinux/selinux.h`
- Daily-drive install: always build and install the latest binary locally so the user can run `copy` from any directory — `cargo install --path . --locked` puts it on `PATH` at `~/.cargo/bin/copy`. Re-run after changes so the daily driver stays current.

`.cargo/config.toml` empties `AI_AGENT`, `AGENT` and `CI` and turns accessible
mode off for `cargo test` and `cargo run`, so both print the usual text also when
an agent runs them.

`spacecraft` is the default branch, so visitors and the install commands get our work.
`main` only mirrors upstream: never link to it.

GitHub Actions runs most of these on every pull request to `spacecraft`
(`.github/workflows/ci.yml`), and a pull request is merged only when they pass.
CI does not run the pairs of options, the fuzzing, the budgets or the Nix build,
so run those yourself. Pushing a tag such as `copy-v1.2.3` publishes a release:
never do that without the maintainer's go-ahead.

## Architectural Invariants

- `src/main.rs` and `src/bin/move.rs` only call `cli::run::main`. Everything around the work of both programs is there: parsing, signals, output and the exit code.
- Copying is a two-phase pipeline: build a complete `CopyPlan` in `utility/preprocess.rs`, then execute it in `core/copy.rs`.
- `copy` is the root action. `config`, `schema` and `describe` are commands only as the first word, after nothing but output options (`leading_command` in `src/cli/run.rs`); anywhere else they are file names. Greedy source positionals would otherwise swallow `copy config show`.
- Config precedence is defaults → system → user → project → CLI. Invalid discovered config files are errors, not ignored fallbacks. `--config PATH` means defaults → that file → CLI.
- `CopyOptions::none()` and `CopyOptions::from_config()` must stay in sync when adding fields.
- `preprocess.rs` decides whether each item becomes a file, symlink, hardlink, resume skip, or directory task. Do not duplicate that routing in execution.
- Directory creation is sequential. File copies use a Rayon thread pool sized by `options.parallel`.
- Existing files are replaced only with consent (`src/utility/overwrite.rs`). `copy` settles every question on the finished plan and `move` before its first rename, so a refusal (exit 2) changes nothing; `Settled::guard` then catches files that appear later. Every new way to replace a file must go through this. Only `--yes` skips the question; no config key may.
- `copy_core()` tries hardlink preservation, reflink, Linux `copy_file_range`, then buffered fallback.
- A failed file does not stop the others; failures are reported together, as GNU `cp` does. User SIGINT/SIGTERM sets `options.abort` and maps to exit code 130 or 143 in `src/cli/run.rs`.
- `--verify` (`src/utility/verify.rs`) runs programs of the system for all algorithms but XXH3. A new one needs its checksum of no data, reads standard input, and is never given a file name. Do not add hashing crates for it. `copy_verified` in `core/copy.rs` writes and checks beside the destination and then renames; it must refuse whatever the direct path in `copy_core` refuses.
- `README.md` and `README_CRATES.md` must stay in sync for user-facing behavior, install instructions, licensing, and release references.
- `move` (`src/bin/move.rs`, `src/core/move_op.rs`, `src/cli/move_args.rs`) is a thin second binary over the same library. It tries `std::fs::rename` first and falls back to `copy()` + source removal on `EXDEV` (cross-device) or when `--exclude` must leave part of a directory behind. The fallback lists the source (`src/core/inventory.rs`), stages the copy on the destination filesystem, compares it with the list, flushes it to the storage, and renames it into place. Only listed items that did not change are deleted; never remove an existing target beforehand, and never delete the source unless the copy succeeded. `tests/data_loss.rs` holds every case that once destroyed data.

- `tests/exhaustive.rs` runs the programs on every combination of source, destination, consent and option, and checks rules that hold for all. A new option belongs in its list. Fix the program and not the rule when it fails, unless the rule is wrong.

## Requirements

`doc/requirements.toml` holds what the programs promise. `tests/traceability.rs`
fails when a requirement has no `// Verifies: CPY-SRS-NNN` in a test, or no
`// Implements:` in `src`. New behavior that a user can rely on gets a new
requirement with the next number. Numbers are never reused; a requirement that is
dropped gets the status `withdrawn`. The ceilings of the budgets are not raised
to make a slower program pass.

A new dependency needs a record in `DEPENDENCIES.md`, written before it is added.
Every `unsafe` block needs a `SAFETY` comment, which clippy checks.

## Forbidden Patterns

- Do not ignore filesystem errors in production copy paths. Backup creation, destination removal, xattr preservation, and destination creation failures must propagate.
- Do not use `println!` or `eprintln!`. All output goes through `Reporter` (`src/report.rs`), which knows the format, the color and the severity floor. stdout carries only data and the `-v` lines.
- Do not add `unwrap()` or `expect()` in production paths for user input, filesystem state, config parsing, or CLI parsing.
- Do not make `selinux-support` a default feature; it requires system headers.
- Do not rename `tests/intergration.rs`; the misspelling is part of existing command/docs references.
- Do not remove upstream MIT attribution or `LICENSES/MIT.txt`.
- Do not touch unrelated dirty worktree files. In particular, inspect existing changes before editing `AGENTS.md` or other root docs.

## Environment Expectations

- Rust stable with edition 2024 support; the oldest supported version is 1.88 (`rust-version`).
- `cargo`, `rustc`, `clippy`, and `rustfmt` are expected.
- Use `rg` for search and `fd` for file discovery (per `spacecraft-cli-preference`).
- `cargo test` is the baseline; `cargo nextest` is not required by this repo.
- Avoid broad auto-formatting outside Rustfmt-managed Rust files unless the task explicitly calls for it.
- Nix may be available for ephemeral tooling such as `reuse`; prefer `nix-shell -p reuse --run "reuse lint"` over permanent installs.
- Default builds need no SELinux system library. All-features builds require libselinux development headers.
- GNU compatibility scripts in `tests/gnu/*.sh` are standalone and require a built `copy` binary on `PATH`; they are not part of `cargo test`.

## Where To Look

- CLI args and validation: `src/cli/args.rs`
- Config schema and merge behavior: `src/config/schema.rs`, `src/config/loader.rs`
- Copy planning: `src/utility/preprocess.rs`
- Overwrite consent and prompts: `src/utility/overwrite.rs`, tested on a pseudo-terminal in `tests/overwrite.rs`
- Copy execution and cancellation: `src/core/copy.rs`
- Linux fast path: `src/core/fast_copy.rs`
- Files with holes: `src/core/sparse.rs`. Pipes and devices: `src/utility/stream.rs`; do
  not wait for them with `poll`, which can miss the end of a pipe on macOS
- Preservation logic: `src/utility/preserve.rs`
- Error types: `src/error.rs`
- Error codes, exit codes and hints: `src/problem.rs`. A hint is a command that is safe to run and never suggests `--yes`; one that repeats the user's command adds `--dry-run`, except for `--resume` after an interruption
- Output formats and messages: `src/report.rs`; the options for them: `src/cli/output.rs`
- Themes and accessible mode: `src/appearance/`, tested in `tests/appearance.rs`. The canonical theme file is `assets/steelbore.toml`, a copy from the `steelbore-color-palette` skill. After replacing it, update `table.rs` until its test passes; never write a color anywhere else
- `schema`, `describe` and the examples in `--help`: `src/cli/introspect.rs`. A new command needs an entry in `FACTS`; a new output field belongs in its schema there
- Tests of output, exit codes and schemas: `tests/cli_standard.rs`
- The manual: `doc/copy.texi`; `doc/requirements.texi` is made from `doc/requirements.toml`
- Integration tests: `tests/intergration.rs`
- Standalone GNU compatibility scripts: `tests/gnu/`
- Move binary, engine, and CLI: `src/bin/move.rs`, `src/core/move_op.rs`, `src/cli/move_args.rs`
- Packaging and the release: `packaging/`, `.github/workflows/release.yml`

## Release Notes For Agents

Our tags are `copy-v1.2.3`; `v1.2.3` is upstream's. To make a release:

1. Set the version in `Cargo.toml`, `Cargo.lock`, `doc/copy.texi`, the READMEs, `SECURITY.md`,
   and the files in `packaging/`. Give the heading in `CHANGELOG.md` its date.
2. If `Cargo.lock` changed, take the crates in `packaging/guix.scm` from
   `guix import crate -f Cargo.lock copy`.
3. Commit, then run `packaging/check.sh`. It names each file in `packaging/` that
   lacks the checksum of the source archive. Every later change outside
   `packaging/` changes that checksum.
4. Install the three packages in clean environments, and record it in
   `packaging/MANIFEST.md`. They want an archive that is not published yet, so
   give it to them first: `nix-store --add-fixed sha256 FILE`, `guix download
   file://FILE`, or a copy next to `PKGBUILD`. All three still check it.
   Start the release job by hand for a trial run, and see that the programs ran on an
   ARM Mac: publishing does not wait for that.
5. After the merge, and with the maintainer's go-ahead, push a signed tag.

## Standards Compliance

This project follows the Spacecraft Software CLI Standard, except for the
`cp`-compatible behavior and the gaps listed in `COMPLIANCE.md`. The `spacecraft-cli-standard` and
`spacecraft-agentic-cli` skills are authoritative for new CLI surface design;
this file records project-specific invariants and current exceptions only.

## Claude Code

Only Claude Code acts on this section.

### Skills to load

- `spacecraft-steelbore-standard` — licensing, posture, REUSE, time and unit policy.
- `microsoft-rust-guidelines` — required before writing or modifying any Rust.
- `spacecraft-cli-standard` — structural CLI Standard rules for CLI-surface work.
- `spacecraft-agentic-cli` — agent-facing UX and context-file guidance.
- `spacecraft-cli-preference` — preferred command-line tools (`rg`, `fd`, `bat`, `jaq`).
- `spacecraft-cli-shell` — shell syntax and portability checks.
- `spacecraft-missing-pkg` — when a needed tool is missing; prefer ephemeral Nix or Guix runners.

### MCP servers expected

None. There is no `copy mcp`.

### engram scope

The engram scope for this project is `copy`, not the folder name `cpx`. Give the
scope each time: `/engram-ingest copy`, `/engram-context copy`, or
`--scope copy` on the command line.
