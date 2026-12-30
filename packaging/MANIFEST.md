<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Release manifest: copy 0.3.1

`copy` and `move` for Linux, and for the first time for macOS. It also removes the
incomplete copy that 0.3.0 left when Ctrl-C stopped the copy of a file with holes.
**Do not use releases up to v0.1.5: they can lose data.**

Since 0.3.0, both programs ask before they replace a file. Scripts that overwrite
files need `--yes`. See
[CHANGELOG.md](https://github.com/Spacecraft-Software/copy/blob/copy-v0.3.1/CHANGELOG.md).

## Identity

| | |
|---|---|
| Version | 0.3.1, 2026-12-30 |
| Tag | `copy-v0.3.1`, signed; its time is that of the release |
| Assurance category | A (The Steelbore Standard v2.26, §19) |
| Maintainer | Mohamed Hammad, <Mohamed.Hammad@SpacecraftSoftware.org> |

## Files

| File | Contents |
|---|---|
| `copy-0.3.1.tar.gz` | Source, without `packaging/` |
| `copy-linux-x86_64-musl.tar.gz`, `copy-linux-aarch64-musl.tar.gz`, `copy-linux-armv7-musl.tar.gz` | Static programs, manual and licenses |
| `copy-macos-x86_64.tar.gz`, `copy-macos-aarch64.tar.gz` | Programs for Intel and ARM Macs, manual and licenses |
| `copy-0.3.1.cdx.json` | Bill of materials, CycloneDX 1.5 |
| `SHA256SUMS` | Checksums of all files |

SHA-256 of the source, as in the three package definitions:
`d2b1b6744d49270fa1fc7e0a58efd1cd4eef549cbb52bebb21ef341ab07781df`

## Provenance

The compiler is pinned in `rust-toolchain.toml` (1.97.1), the crates in
`Cargo.lock`, and the Nix packages in `flake.lock`. Release builds use the default
settings of Cargo; `-C target-cpu=native` is off because the programs must run on
other computers, and link-time optimization is off because it was not measured.

`packaging/source-archive.sh` makes the same source archive from the tag every
time. `packaging/build-programs.sh` makes the programs from it; two builds on one
computer were identical. Other computers were not compared.

## Verification

- 80 requirements, all verified; 1 withdrawn. `cargo test --test traceability`
  writes the matrix.
- Every pair of options in every case: 290,724 cases of `copy`, 28,560 of `move`.
- GNU `cp` tests: 51 pass, 9 known differences, 10 skipped.
- The tests also pass in a release build with overflow checks, and on macOS 26 with an
  Intel and an ARM processor. The two rows above were run on Linux only.
- No mutation tests were made, and a real power cut was not tried.

## Validation

On 2026-12-30 each package was built from the source archive above, installed,
used and removed again: ask before overwriting, copy with `--verify`, move.

| Package | Where | Result |
|---|---|---|
| Nix | x86_64, new profile | Passed, with the tests |
| Guix 1.5.0 | x86_64, new profile | Passed, with the tests |
| Arch Linux | x86_64, new container | Passed, with the tests |
| Static programs | x86_64 and aarch64 machines; armv7 in an emulator | Passed |
| Programs for macOS | macOS 26, Intel | Passed |

## Budgets

| Limit | Measured | Margin |
|---|---|---|
| Program file, 5 MiB | `copy` 4.37, `move` 4.30 MiB | 13% and 14%, amber: the next large feature will not fit |
| One byte, 10 ms | 2.1 ms | 79%, green |
| Memory for a large tree, 64 MiB | 10.5 MiB | 84%, green |
| 10,000 files of 4 KiB, 1 s | 0.07 s | 93%, green |
| One file of 1 GiB, 1 s | 0.40 s | 60%, green |
| Allocations for one byte, 10,000 | 1,367 | 86%, green |

## Known issues

- macOS: experimental. The program for ARM was built on an Intel Mac. The programs are not signed by a registered developer, so macOS
  may block a file that a browser downloaded; `install.sh` and `curl` avoid that.
  Access control lists are not carried over there.
- `copy --verify` needs free space for a second copy of each file it replaces.
- Differences from GNU `cp`: `docs/gnu-compat.md`.

## Conformance

No conformance is claimed yet. `COMPLIANCE.md` lists what is missing.
