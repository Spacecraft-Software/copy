<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Dependencies

What `copy` and `move` are built from, and what happens if a part is abandoned
(Standard §24). The figures are of 2026-12-30: versions from `Cargo.lock`,
releases from crates.io, advisories from RUSTSEC. *Unsafe code* counts the word
`unsafe` in the crate's own source. *Weight* is the number of other crates that it
brings along on all platforms; many share them. No crate is there in two versions.

`tests/traceability.rs` fails when a direct dependency has no record here. Read
the records again before each release.

## Findings

- `jwalk`, which is unmaintained, was replaced with `ignore` on 2026-12-30.
  `ignore` lists a tree faster, but `copy` as a whole takes as long as before.
- Several crates are behind their newest release. None of the versions in use has
  an open advisory.

## `clap`

- **Purpose:** Reads the command line and prints `--help`. Without it: our own parser for about 40 options
- **Provenance:** clap-rs/clap, by the clap maintainers; MIT or Apache-2.0
- **Maintenance:** 4.5.53 in use. Newest: 4.6.10 on 2026-11-24, 19 releases in a year; active
- **Security history:** None in RUSTSEC
- **Unsafe code:** None in the crate itself
- **Weight:** 20
- **Alternatives:** `lexopt` and `pico-args` are smaller, but have no help text, no conflicts between options, and nothing that `schema` could be made from
- **Exit plan:** Stay on the last good version; the parser is behind `cli/args.rs` and `cli/move_args.rs`

## `filetime`

- **Purpose:** Sets the modification time of a copy, also of a symbolic link
- **Provenance:** alexcrichton/filetime; MIT or Apache-2.0
- **Maintenance:** 0.2.26 in use. Newest: 0.2.30 on 2026-11-16, 4 releases in a year; active
- **Security history:** None
- **Unsafe code:** 19 uses, around system calls that set times
- **Weight:** 16
- **Alternatives:** `std::fs::File::set_times` cannot reach a symbolic link; `nix` can (`utimensat`)
- **Exit plan:** Call `utimensat` through `nix`, about 20 lines

## `ignore`

- **Purpose:** Lists the tree that is copied, on several threads. Its rules for ignored files are off
- **Provenance:** BurntSushi/ripgrep, one maintainer; Unlicense or MIT
- **Maintenance:** 0.4.35 in use, the newest, of 2026-11-22; ten releases in a year
- **Security history:** None
- **Unsafe code:** None in the crate itself
- **Weight:** 12
- **Alternatives:** `walkdir` (one thread, a third of the speed), `dua-core` (does not follow links, for `-L`), about 40 lines of our own on `rayon`
- **Exit plan:** Write those lines: they were as fast in a trial. Only `list_tree` in `utility/preprocess.rs` uses it

## `indicatif`

- **Purpose:** Draws the progress bar
- **Provenance:** console-rs/indicatif; MIT
- **Maintenance:** 0.18.3 in use. Newest: 0.18.6 on 2026-07-01, 3 releases in a year; active
- **Security history:** None
- **Unsafe code:** None in the crate itself
- **Weight:** 21
- **Alternatives:** Our own drawing code; accessible mode already prints plain lines without it
- **Exit plan:** Draw one line ourselves, or keep only the plain lines

## `libc`

- **Purpose:** Types and constants of the system, `lseek64`, `umask`, `chown`, `mkfifo`
- **Provenance:** rust-lang/libc, by the Rust project; MIT or Apache-2.0
- **Maintenance:** 0.2.192 in use. Newest: 0.2.192 on 2026-12-20, 18 releases in a year; active
- **Security history:** None
- **Unsafe code:** It declares the C interface, so every call is unsafe. We depend on the declarations being right
- **Weight:** 0
- **Alternatives:** `rustix` has safe calls; `nix` covers part of them
- **Exit plan:** Move the five calls to `nix` or `rustix`

## `xxhash-rust`

- **Purpose:** Compares the content of files for `--resume` and `--verify`
- **Provenance:** DoumanAsh/xxhash-rust, one maintainer; BSL-1.0
- **Maintenance:** 0.8.15 in use. Newest: 0.8.21 on 2026-11-15, 6 releases in a year; active
- **Security history:** None
- **Unsafe code:** 29 uses, for vector instructions. A mistake there could make two files look equal
- **Weight:** 0
- **Alternatives:** `twox-hash`; comparing the bytes directly needs no hash
- **Exit plan:** Compare the two files byte by byte, about 20 lines

## `nix`

- **Purpose:** `poll` for questions and pipes, `copy_file_range`, and `syncfs` and `posix_fadvise` to get data to the storage and read it back; in tests also pseudo-terminals and signals
- **Provenance:** nix-rust/nix, by several maintainers; MIT
- **Maintenance:** 0.30.1 in use. Newest: 0.32.0 on 2026-11-17, 6 releases in a year; active
- **Security history:** RUSTSEC-2021-0119, memory corruption in `getgrouplist`; fixed in four release lines. We do not call it
- **Unsafe code:** 838 uses, one per system call. The four that we call are load-bearing
- **Weight:** 3
- **Alternatives:** `rustix`, which is just as good; `libc` would put the unsafe code here
- **Exit plan:** Move to `rustix`; four calls

## `num_cpus`

- **Purpose:** Says how many threads list a tree
- **Provenance:** seanmonstar/num_cpus, one maintainer; MIT or Apache-2.0
- **Maintenance:** 1.17.0 in use. Newest: 1.17.0 on 2025-05-30, no release in a year; finished, not archived
- **Security history:** None
- **Unsafe code:** 18 uses, to ask the system
- **Weight:** 2
- **Alternatives:** `std::thread::available_parallelism`
- **Exit plan:** Use the standard library, one line

## `pathdiff`

- **Purpose:** Finds the relative path for `--symbolic-link=relative`
- **Provenance:** Manishearth/pathdiff; MIT or Apache-2.0
- **Maintenance:** 0.2.3 in use. Newest: 0.2.3 on 2024-11-25, no release in a year; finished, not archived
- **Security history:** None
- **Unsafe code:** None
- **Weight:** 0
- **Alternatives:** None of the same size
- **Exit plan:** Copy the one function here (§4.2)

## `reflink-copy`

- **Purpose:** Lets a copy share its data with the source on file systems that can
- **Provenance:** cargo-bins/reflink-copy, by the cargo-bins group; MIT or Apache-2.0
- **Maintenance:** 0.1.28 in use. Newest: 0.1.35 on 2026-12-25, 7 releases in a year; active
- **Security history:** None
- **Unsafe code:** 11 uses, around one system call
- **Weight:** 22
- **Alternatives:** The `FICLONE` call through `libc`
- **Exit plan:** Call `FICLONE` ourselves, about 15 lines

## `rayon`

- **Purpose:** Copies several files at once
- **Provenance:** rayon-rs/rayon, by several maintainers; MIT or Apache-2.0
- **Maintenance:** 1.11.0 in use. Newest: 1.12.0 on 2026-04-14, 1 release in a year; mature
- **Security history:** None
- **Unsafe code:** 67 uses in the crate, more in `rayon-core`. We depend on it being sound
- **Weight:** 5
- **Alternatives:** `std::thread::scope` with our own queue
- **Exit plan:** `std::thread::scope`; one place uses it

## `xattr`

- **Purpose:** Reads and writes extended attributes
- **Provenance:** Stebalien/xattr, one maintainer; MIT or Apache-2.0
- **Maintenance:** 1.6.1 in use. Newest: 1.7.0 on 2026-10-28, 1 release in a year; active
- **Security history:** None
- **Unsafe code:** 16 uses, around the system calls
- **Weight:** 7
- **Alternatives:** `rustix` has the same calls
- **Exit plan:** Use `rustix`

## `selinux`

- **Purpose:** Keeps the security context. Optional, off by default (`selinux-support`)
- **Provenance:** codeberg.org/koutheir/selinux, one maintainer; MIT
- **Maintenance:** 0.5.3 in use. Newest: 0.7.2 on 2026-12-02, 7 releases in a year; active. It moved from GitHub, where the old repository is archived
- **Security history:** None
- **Unsafe code:** 246 uses, around the C library `libselinux`
- **Weight:** 20
- **Alternatives:** The `security.selinux` attribute through `xattr`
- **Exit plan:** Write the attribute through `xattr`, or drop the feature

## `globset`

- **Purpose:** Matches `--exclude` patterns
- **Provenance:** BurntSushi/ripgrep; MIT or Unlicense
- **Maintenance:** 0.4.18 in use. Newest: 0.4.22 on 2026-11-22, 4 releases in a year; active
- **Security history:** None
- **Unsafe code:** None in the crate itself
- **Weight:** 13
- **Alternatives:** `glob` matches one pattern at a time
- **Exit plan:** Stay on the last good version, or use `glob`

## `serde`

- **Purpose:** Turns configuration files into settings and back
- **Provenance:** serde-rs/serde; MIT or Apache-2.0
- **Maintenance:** 1.0.228 in use. Newest: 1.0.230 on 2026-12-08, 2 releases in a year; mature
- **Security history:** None
- **Unsafe code:** 2 uses
- **Weight:** 6
- **Alternatives:** Reading the TOML tables by hand
- **Exit plan:** Read the tables by hand; the settings are about 25 keys

## `toml`

- **Purpose:** Reads configuration and theme files
- **Provenance:** toml-rs/toml; MIT or Apache-2.0
- **Maintenance:** 0.9.11 in use. Newest: 1.2.3 on 2026-11-25, 23 releases in a year; active
- **Security history:** None
- **Unsafe code:** None in the crate itself
- **Weight:** 14
- **Alternatives:** `basic-toml`, which is smaller and has poorer messages
- **Exit plan:** `basic-toml`

## `dirs`

- **Purpose:** Finds the directory for the user's configuration
- **Provenance:** dirs-dev/dirs-rs, now at codeberg.org/dirs/dirs-rs; MIT or Apache-2.0
- **Maintenance:** 6.0.0 in use. Newest: 7.0.0 on 2026-09-05, 1 release in a year; active. The repository on GitHub is archived because of the move
- **Security history:** RUSTSEC-2020-0053 called it unmaintained; it has a maintainer again
- **Unsafe code:** None in the crate itself
- **Weight:** 18
- **Alternatives:** `XDG_CONFIG_HOME` and `HOME` by hand
- **Exit plan:** Read the two variables ourselves, about 10 lines on Linux

## `signal-hook`

- **Purpose:** Learns of Ctrl-C and a termination signal
- **Provenance:** vorner/signal-hook, one maintainer; MIT or Apache-2.0
- **Maintenance:** 0.4.1 in use. Newest: 0.4.7 on 2026-12-27, 6 releases in a year; active
- **Security history:** None
- **Unsafe code:** 39 uses, in the signal handlers. We depend on it being sound
- **Weight:** 5
- **Alternatives:** `ctrlc`, which cannot tell the two signals apart
- **Exit plan:** Block the signals and wait for them with `nix`

## `serde_json`

- **Purpose:** Prints JSON
- **Provenance:** serde-rs/json; MIT or Apache-2.0
- **Maintenance:** 1.0.157 in use. Newest: 1.0.157 on 2026-12-07, 9 releases in a year; active
- **Security history:** RUSTSEC-2026-0649, -0650 and -0659, all fixed in 1.0.157 or before, which is the least version that `Cargo.toml` accepts. The programs only write JSON and never read it
- **Unsafe code:** 13 uses
- **Weight:** 14
- **Alternatives:** Writing JSON by hand, with the escaping
- **Exit plan:** Stay on the last good version

## `jiff`

- **Purpose:** Prints the time in ISO 8601
- **Provenance:** BurntSushi/jiff; MIT or Unlicense
- **Maintenance:** 1.1.1 in use. Newest: 1.1.1 on 2026-12-09, 35 releases in a year; active
- **Security history:** None
- **Unsafe code:** 79 uses
- **Weight:** 12
- **Alternatives:** `chrono`; the calculation by hand
- **Exit plan:** Calculate the date ourselves, about 20 lines

## Only for tests

These are not part of the programs. `nix` is used there too.

## `assert_cmd`

- **Purpose:** Runs the programs in tests
- **Provenance:** assert-rs/assert_cmd; MIT or Apache-2.0
- **Maintenance:** 2.1.1 in use. Newest: 2.2.2 on 2026-05-11, 5 releases in a year; active
- **Security history:** None
- **Unsafe code:** None
- **Weight:** 24
- **Alternatives:** `std::process::Command`
- **Exit plan:** `std::process::Command`

## `assert_fs`

- **Purpose:** Makes test files
- **Provenance:** assert-rs/assert_fs; MIT or Apache-2.0
- **Maintenance:** 1.1.3 in use. Newest: 1.1.4 on 2026-05-26, 1 release in a year; active
- **Security history:** None
- **Unsafe code:** None
- **Weight:** 48
- **Alternatives:** `tempfile`, which newer tests use
- **Exit plan:** `tempfile`

## `predicates`

- **Purpose:** Checks output in tests
- **Provenance:** assert-rs/predicates-rs; MIT or Apache-2.0
- **Maintenance:** 3.1.3 in use. Newest: 3.1.4 on 2026-02-11, 1 release in a year; active
- **Security history:** None
- **Unsafe code:** 10 uses
- **Weight:** 11
- **Alternatives:** `str::contains`
- **Exit plan:** `str::contains`

## `tempfile`

- **Purpose:** Makes temporary directories in tests
- **Provenance:** Stebalien/tempfile; MIT or Apache-2.0
- **Maintenance:** 3.23.0 in use. Newest: 3.27.0 on 2026-03-11, 3 releases in a year; active
- **Security history:** None
- **Unsafe code:** 3 uses
- **Weight:** 14
- **Alternatives:** `std::env::temp_dir` with our own names
- **Exit plan:** Our own names
