# copy

<div align="center">

**A modern, fast file copy tool for Linux with progress bars, resume capability, and more.**

[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL--3.0--or--later-blue.svg)](LICENSE)
[![CI](https://github.com/Spacecraft-Software/copy/actions/workflows/ci.yml/badge.svg)](https://github.com/Spacecraft-Software/copy/actions/workflows/ci.yml)


[Features](#features) •
[Installation](#installation) •
[Quick Start](#quick-start) •
[Documentation](#documentation)

</div>

---

> [!NOTE]
> **Personal fork.** `copy` is a personal, modified fork of [**cpx**](https://github.com/11happy/cpx) by Bhuminjay Soni ([@11happy](https://github.com/11happy)) — rebranded from `cpx` to `copy` and adapted for my own use. It is **not** affiliated with or endorsed by the upstream project and is maintained on a best-effort basis. For the original, actively maintained tool, use [11happy/cpx](https://github.com/11happy/cpx).

## Why copy?

`copy` is a modern replacement for the traditional `cp` command, built with Rust for maximum performance and safety on Linux systems.

![one](https://github.com/user-attachments/assets/85fdbe39-2635-41b0-a00a-27ba7d2e8e60)

## Features
- 🚀 Fast parallel copying (upto 5x faster than cp [benchmarks](docs/benchmarks.md))
- 📊 Beautiful progress bars (customizable)
- ⏸️ Resume interrupted transfers
- 🛑 Graceful Ctrl+C handling with resume hints
  ![four](https://github.com/user-attachments/assets/11c9ecb8-ea57-4162-9772-bdf071f61848)
- 🎯 Exclude patterns (gitignore-style)
- 🕳️ Sparse files stay sparse (SEEK_DATA/SEEK_HOLE), reflink/CoW copies where supported
- 🧪 Tested against the GNU coreutils `cp` test suite ([details](docs/gnu-compat.md))
- ⚙️ Flexible configuration





## Installation

### Quick Install
This needs [Rust](https://rustup.rs) 1.88 or later, and installs `copy` and `move`:
```bash
cargo install --locked --git https://github.com/Spacecraft-Software/copy copy
```

> **Do not use `install.sh` yet.** It installs the newest release, v0.1.5. That
> release has no `move`, and its `copy` overwrites files without asking.

### Arch Linux (AUR)
A first-party PKGBUILD lives in [`packaging/aur/`](packaging/aur/). Build and install it from a checkout:
```bash
cd packaging/aur && makepkg -si
```
> An official AUR upload will track this PKGBUILD. (The older community `cpx-copy` package predates the rename.)


### Nix / NixOS
This repo is a flake. Run or install `copy` straight from GitHub:
```bash
nix run github:Spacecraft-Software/copy -- --help
nix profile install github:Spacecraft-Software/copy
```
For a dev shell with the Rust toolchain, run `nix develop`.


### GNU Guix
A [`guix.scm`](guix.scm) is provided. Guix builds offline, so vendor the crates once, then build:
```bash
cargo vendor guix/vendor
guix build -f guix.scm
```
(Needs a Guix `rust` ≥ 1.88 for edition 2024.)

### Optional SELinux Support

The default feature set has no SELinux system dependency. Building with
`--features selinux-support` requires libselinux development headers that
provide `selinux/selinux.h` (for example, `libselinux-devel` or the equivalent
package for your distribution).


### From Source
```bash
cargo install --locked --git https://github.com/Spacecraft-Software/copy copy
copy --version
```

### Pre-built Binaries

Prebuilt Linux binaries are attached to each [release](https://github.com/Spacecraft-Software/copy/releases). The newest release is **v0.1.5**. It is older than this page: it has no `move`, and its `copy` overwrites files without asking.

| Target | Asset |
|--------|-------|
| x86_64 (glibc) | `copy-linux-x86_64.tar.gz` |
| x86_64 (musl, static) | `copy-linux-x86_64-musl.tar.gz` |
| aarch64 | `copy-linux-aarch64.tar.gz` |
| armv7 | `copy-linux-armv7.tar.gz` |

```bash
# Example: x86_64 (glibc)
curl -fsSL https://github.com/Spacecraft-Software/copy/releases/download/v0.1.5/copy-linux-x86_64.tar.gz | tar xz
./copy --version
```

## Quick Start

### Basic Usage
```bash
# Copy a file
copy source.txt dest.txt

# Copy directory recursively
copy -r source_dir/ dest_dir/

# exclude build artifacts
copy -r -e "node_modules" -e ".git" -e "target" my-project/ /backup/

# Resume interrupted transfer
copy -r --resume large_dataset/ /backup/

# Copy with full attribute preservation
copy -r -p=all photos/ /backup/photos/
```

**See [examples.md](docs/examples.md) for detailed workflows and real-world scenarios.**

## Key Options

`copy` and `move` never replace an existing file on their own. They ask first,
and Enter means no. `--yes` skips the question; `-f`, `-b`, `-u` and config files
do not. With no terminal, or under an agent or CI job, they stop with exit code 2
before changing anything. Scripts that overwrite files need `--yes`.

`-p`, `-s`, `-b`, `--reflink` and `--verify` take their optional value only with `=`, as in `-p=all`.

```
copy [OPTIONS] <SOURCE>... <DESTINATION>
copy [OPTIONS] -t <DIRECTORY> <SOURCE>...

Arguments:
  <SOURCE>...       Source file(s) or directory(ies)
  <DESTINATION>     Destination file or directory (omitted with -t)

Input/Output Options:
  -t, --target-directory <DIRECTORY>
                           Copy all SOURCE arguments into DIRECTORY
  -e, --exclude <PATTERN>  Exclude files matching pattern (supports globs, comma-separated)

Copy Behavior:
  -r, -R, --recursive      Copy directories recursively
  -a, --archive            Same as -r --no-dereference --preserve=all
  -j <N>                   Number of parallel operations [default: 4]
  -v, --verbose            Print each 'src' -> 'dst' as it is copied
  -u, --update             Copy only when SOURCE is newer than DEST or DEST is missing
  -n, --no-clobber         Never overwrite an existing file
      --resume             Resume interrupted transfers (compares the content)
  -f, --force              Remove and retry if destination cannot be opened
      --yes                Overwrite existing files without asking
  -i, --interactive        Ask before each overwrite (the default); wins over --yes
      --parents            Use full source file name under DIRECTORY
      --attributes-only    Copy only attributes, not file data
      --remove-destination Remove destination file before copying

Link and Symlink Options:
  -s, --symbolic-link[=MODE]
                           Create symlinks instead of copying [auto|absolute|relative]
  -l, --link               Create hard links instead of copying
  -P, --no-dereference     Never follow symbolic links in SOURCE
  -L, --dereference        Always follow symbolic links in SOURCE
  -H, --dereference-command-line
                           Follow symbolic links only on command line

Preservation:
  -p, --preserve[=ATTRS]   Preserve attributes [default|all|mode,timestamps,ownership,...]
                           Available: mode, ownership, timestamps, links, context, xattr

Backup and Reflink:
  -b, --backup[=MODE]      Backup existing files [none|simple|numbered|existing]
      --reflink[=WHEN]     CoW copy if supported [auto|always|never]

Verification:
      --verify[=ALGORITHM] Read each copy and its source again and compare checksums
                           [xxh3|md5|sha1|sha224|sha256|sha384|sha512|sha3-256|
                           sha3-512|blake2b|blake3|sm3|xxh64|xxh128]; also --chksum

Configuration:
      --config <PATH>      Use custom config file
      --no-config          Ignore all config files

Output:
      --dry-run            Show what would be done, and change nothing
      --json               Print the result as JSON
      --format <FORMAT>    Output format [json|jsonl|yaml|csv]
      --fields <FIELDS>    Only these fields, comma-separated
  -0, --print0             Print each destination path, ended by a NUL byte
  -q, --quiet              Print errors only
      --color <WHEN>       Use color [auto|always|never]
      --no-color           Same as --color never
      --theme <NAME>       Color theme, such as steelbore or tokyonight-light
      --accessible         Output for screen readers: plain lines, no animation
      --no-accessible      Turn that off, whatever the environment says

Other:
  -h, --help               Print help information
  -V, --version            Print version information
```

## Checking copies

`--verify` reads every copied file and its source again and compares checksums.
A difference is an error: the wrong copy is removed, and `move` keeps the source.
`copy` puts a file in its place only after the check, so a bad copy never replaces
a good file. That needs room for both. `--chksum` is the same option.

```bash
copy -r --verify photos/ /mnt/backup/          # XXH3, built in and fastest
move --verify=sha256 disk.img /mnt/archive/    # with sha256sum
```

All algorithms but `xxh3` need a program that is installed, such as `sha256sum`,
`b2sum`, `b3sum`, `cksum`, `xxhsum` or `openssl`. If there is none, `copy` and
`move` say which algorithms this system has, and change nothing. Named pipes and
devices cannot be read twice, so they are refused as a source; inside a directory,
a named pipe is made again, without data. A `move` on one file system only
renames, so there is nothing to compare, except for a directory with `--exclude`,
which is copied.

## Scripts and agents

`copy` and `move` print text by default, also into a pipe. They print JSON with
`--json`, when `AI_AGENT` or `AGENT` is set to anything, or when `CI` is true.
Results go to stdout; messages and errors go to stderr.

```bash
copy --dry-run -r site/ /srv/www/       # what would be copied and overwritten
copy --json -v a.txt b.txt backup/      # the result, with every action
copy --json --fields files,bytes_total -r src/ dst/
copy schema                             # commands, options and output as JSON Schema
move describe                           # a short summary for tools
```

An error has a code and a hint, which is a command that is safe to run:

```
[ERROR] source `notes.txt` does not exist
  hint: ls -la .
```

The one exception: after Ctrl-C, the hint is your own command with `--resume`.

| Exit code | Meaning |
|---|---|
| 0 | Done, or skipped as asked |
| 1 | Another failure, or you declined to replace a file |
| 2 | Wrong usage, or `--yes` is needed. Nothing was changed |
| 3 | A file or directory does not exist |
| 4 | Permission denied |
| 5 | Conflict, such as copying a file onto itself |
| 130, 143 | Stopped by Ctrl-C or by a termination signal |

`schema`, `describe` and, for `copy`, `config` are commands. To copy a file with
such a name, write `./schema`.


For complete usage examples, see [examples.md](docs/examples.md)

For complete option reference, run `copy --help`

## Configuration

Set defaults with configuration files:
```bash
# Create config with defaults
copy config init

# View active configuration
copy config show

# See config file location
copy config path
```

**Config locations (in priority order):**
1. `./copyconfig.toml` (project-level)
2. `~/.config/copy/copyconfig.toml` (user-level)
3. `/etc/copy/copyconfig.toml` (system-level, Unix only)

**Example config** (`~/.config/copy/copyconfig.toml`):
```toml
[exclude]
patterns = ["*.tmp", "*.log", "node_modules", ".git"]

[copy]
parallel = 8
recursive = false

[preserve]
mode = "default"

[progress]
style = "detailed"

[reflink]
mode = "auto"
```

**See [configuration.md](docs/configuration.md) for all options and use cases.**

## Themes and accessibility

Colors come from the Steelbore theme that your system or you have chosen, or
from `--theme NAME`. Steelbore Modern is the default. `NO_COLOR` is respected.

`--accessible` is for screen readers and speech synthesizers. Progress is a plain
line such as `Copying: 40%`, at most once per second, and questions and `-v`
lines use words instead of symbols. To keep it on, set `SPACECRAFT_A11Y=1` or
`enabled = true` under `[accessibility]` in the config file.

See [configuration.md](docs/configuration.md#theme) for the details.

## The `move` command

This project also ships a `move` binary — a modern `mv` replacement that reuses the same engine. It renames in place when possible (atomic, instant) and falls back to a copy + source removal only when the rename can't be done atomically (across filesystems, or when `--exclude` leaves part of a directory behind).

```bash
# Rename / move a file
move old.txt new.txt

# Move into a directory
move a.txt b.txt dest/
move -t dest/ a.txt b.txt

# An existing destination is replaced only after you agree
move src dst         # ask before overwriting
move --yes src dst   # overwrite without asking
move -n src dst      # never overwrite
move -u src dst      # only if source is newer
move -b src dst      # back up an existing destination

# Cross-filesystem move that skips logs and preserves attributes
move -e '*.log' -p project/ /mnt/backup/project/
```

Key options: `-t/--target-directory`, `--yes`, `-i/--interactive`, `-f/--force`, `-n/--no-clobber`, `-u/--update`, `-b/--backup`, `-v/--verbose`, and on the cross-device fallback `-j`, `--reflink`, `--verify`, `-e/--exclude`, `-p/--preserve`. Run `move --help` for the full reference. Both `copy` and `move` are installed together by every install method above.

## Performance

`copy` is built for speed. Upstream (`cpx`, the same copy engine) measured on a 24-core Linux box (tmpfs, warm cache,
5 hyperfine runs; `cp` and `copy -j4` are the defaults, `-j16` is what the
[benchmarks](docs/benchmarks.md) use):

| Tree | files | cp | copy -j4 | copy -j16 |
|------|-------|----|---------|----------|
| rust-lang/rust | 63k | 415 ms | 227 ms | **141 ms** |
| torvalds/linux (2.1 GB) | 96k | 962 ms | 430 ms | **240 ms** |
| 200k small files | 200k | 942 ms | 520 ms | **262 ms** |

**See [benchmarks.md](docs/benchmarks.md) for methodology and more comparisons.**

## Documentation

- **[Manual](doc/copy.texi)** - Everything in one Texinfo document, with the requirements and interfaces. `make` builds it as Info and HTML
- **[Configuration Guide](docs/configuration.md)** - Complete config reference
- **[Benchmarks](docs/benchmarks.md)** - Performance analysis and comparisons
- **[Dependencies](DEPENDENCIES.md)** - What the programs are built from, and why
- **[GNU cp compatibility](docs/gnu-compat.md)** - The ported coreutils test suite and the known differences
- **[Contributing](CONTRIBUTING.md)** - How to contribute

## Platform Support

| Platform | Status | Notes |
|----------|--------|-------|
| **Linux** | ✅ Supported | copy_file_range fast path (kernel 4.5+), hole-preserving sparse copies |
| macOS | 🧪 Experimental | compiles and passes the unit/integration tests in CI; not functionally tested on real hardware. Binaries are on the releases page, feedback welcome |
| Windows | 🔄 Planned | To be released |

## Quick Start for Developers
```bash
git clone https://github.com/Spacecraft-Software/copy.git
cd copy

# Run tests
cargo test

# Run clippy
cargo clippy

# Try it out
cargo run -- -r test_data/ test_dest/
```

## Tests

All 68 tests of the [GNU coreutils cp test suite](https://github.com/coreutils/coreutils/tree/master/tests/cp) are ported as independent reimplementations under [tests/gnu](tests/gnu) and run in CI: 49 pass, 10 are documented differences from GNU cp, 9 need root/SELinux or options copy does not have. See [docs/gnu-compat.md](docs/gnu-compat.md).

```bash
cargo build --release
PATH=target/release:$PATH tests/gnu/run.sh
```


This is a personal fork maintained on a best-effort basis; [issue reports](https://github.com/Spacecraft-Software/copy/issues) are welcome.

## Project Posture

`copy` is a personal Spacecraft Software hobby project maintained on a
best-effort basis for the maintainer's own use case. See [NOTICE.md](NOTICE.md)
for the no-warranty/no-liability posture and [CONTRIBUTING.md](CONTRIBUTING.md)
for contribution expectations.

- **Assurance category:** A (Critical), because a failure can destroy files.
  The project does not claim conformance to The Steelbore Standard yet;
  [COMPLIANCE.md](COMPLIANCE.md) lists the departures and the gaps.
- **Support:** best effort on the latest release only, with no backports. Forking
  is encouraged. Report security problems as [SECURITY.md](SECURITY.md) says.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE). The upstream `cpx` code by Bhuminjay
Soni was released under the MIT license; that license text is preserved in
[LICENSES/MIT.txt](LICENSES/MIT.txt). Fork modifications are distributed under
GPL-3.0-or-later.


## Credits

`copy` is a fork of [**cpx**](https://github.com/11happy/cpx) by **Bhuminjay Soni** ([@11happy](https://github.com/11happy)). The original tool — its design and implementation — is entirely their work, reused here under the MIT license. This fork renames the binary to `copy`, flattens the CLI so copy is the root command, adds Nix / AUR / Guix packaging, and migrates the fork distribution to GPL-3.0-or-later; full credit for the underlying tool goes upstream. See [CREDITS.md](CREDITS.md).

## Acknowledgments

Inspired by `ripgrep`, `fd`, and the modern Rust CLI ecosystem.

Built with: [clap](https://github.com/clap-rs/clap), [indicatif](https://github.com/console-rs/indicatif), [rayon](https://github.com/rayon-rs/rayon), [ignore](https://github.com/BurntSushi/ripgrep/tree/master/crates/ignore), and more.

---
