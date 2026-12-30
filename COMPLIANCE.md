<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Compliance register

`copy` and `move` are **Category A** under The Steelbore Standard v2.26 (§19),
because a failure can destroy a user's files. The project does **not** claim
conformance yet: the last table lists what is missing. A clause that is in no
table is applied.

The entries are read again before each release. Milestones are those of the
[PRD](https://github.com/Spacecraft-Software/Docs/blob/main/copy/prd/PRD.md).

## Tailored

The first four keep `cp` behavior where the CLI Standard differs. The maintainer
settled them on 2026-12-29 (PRD §5).

| Clause | Departure | Reason | Date |
|---|---|---|---|
| CLI Standard §3, `--force` | `-f` removes a destination that cannot be opened and tries again. It does not skip the overwrite question; only `--yes` does | `cp` and `mv` users already use `-f` in this sense | 2026-12-29 |
| CLI Standard §5, output into a pipe | A pipe gets text, not JSON. JSON needs `--json`, `--format` or a detected agent or CI job | Scripts read the output of `cp -v` as text | 2026-12-29 |
| CLI Standard §1, stdout carries only data | The `-v` lines go to stdout | `cp -v` and `mv -v` do the same | 2026-12-29 |
| CLI Standard §7, control characters in arguments | Accepted in file names, and escaped in text output. `--print0` prints names unchanged | A copy tool has to handle every name the file system allows | 2026-12-29 |
| §11.6.3 Light or dark | A theme's `dark`, `light` and `follow-color-scheme` keys are read but not used | A terminal program is not told which of the two applies | 2026-12-30 |
| §18 Accessible mode, output into a pipe | Only `--accessible` on the command line changes it. `SPACECRAFT_A11Y`, the config file and the hints apply to a terminal | Scripts read the output of `cp -v` as text | 2026-12-30 |
| §2 Naming | `copy` and `move` are plain names, not codenames | They say which commands they replace | 2026-12-29 |
| CI gates (§3.1, §4.3, §6.5) | GitHub Actions is off. The checks in `AGENTS.md` are run locally before each merge | Avoids billing limits | 2026-12-29 |

## Evidence for Category A

Requirements and their evidence are in `doc/requirements.toml` and the tests; the
matrix is written to `target/tmp/traceability.md`. Results of 2026-12-30:

| Evidence | Result |
|---|---|
| Every combination of source, destination, consent and one option (`tests/exhaustive.rs`) | 41,348 cases of `copy` and 14,280 of `move`, all pass |
| The same with every pair of options | 252,076 and 17,136 cases, all pass |
| Fuzzing of every text parser (`fuzz/`) | 1.3 million inputs in two minutes, no failure |
| Line coverage by the tests, without the exhaustive ones | 89% |
| Budgets (`benches/budgets.rs`) | All kept |

## Not applicable

| Clause | Reason | Date |
|---|---|---|
| §3.1.1 TypeScript | No JavaScript runtime | 2026-12-29 |
| §3.3 Post-quantum cryptography | No cryptography. The resume checksum guards against accidents, not attackers | 2026-12-29 |
| §10 Key bindings | No interactive interface beyond a yes or no question | 2026-12-29 |
| §12 Typography, §13 Design system | No graphical interface | 2026-12-29 |

## Not met yet

| Clause | Missing | Milestone |
|---|---|---|
| CLI Standard, `--format explore` | No interactive view; it prints a warning and falls back to JSON | Not planned |
| CLI Standard, `schema --format anthropic`, `openai`, `gemini`, `mcp` | Recommended only; `schema` prints plain JSON Schema | Not planned |
| Agentic CLI, omitting null fields | An action keeps `"bytes": null`, so that every row has the same fields | Not planned |
| §18.4 Accessibility check | Read through the `espeak-ng` synthesizer, but not yet by a person with a screen reader | Not planned |
| §8 Manual as PDF | `make pdf` has not been tried; it needs TeX. Info and HTML build without a warning. No package installs the manual | M8 |
| §21.2 Mutation testing, worst-case bounds | No `cargo mutants` run, and no written bound for each loop and allocation | Not planned |
| §21.5 Validation | The needs have not been tried on an installed package | M8 |
| §22.2 Budgets before the code | Declared before they were measured, but after the code was written. The program files have 18% and 20% left, which is amber | Not planned |
| §24 `jwalk` | Unmaintained since 2026-08; see `DEPENDENCIES.md` | Not planned |
| §24.2 Pinned toolchain | `flake.lock` pins the compiler of the Nix build only | M8 |
| §5.5 Packaging | Only the Arch package is under `packaging/`, and only the Nix package has been built and tested | M8 |
| §24.3 Bill of materials, §25 Baselines and release manifest | None | M8 |
