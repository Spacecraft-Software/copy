# Changelog

## 0.3.1 - 2026-12-30

- Releases have programs for macOS, and `install.sh` installs them.
- Ctrl-C while a file with holes is copied removes the incomplete copy, and such a file
  is copied whole if its size changes meanwhile.
- On macOS, copying from a pipe ends when the pipe does, files keep their holes, and
  configuration is read from `~/.config`, as the manual says, and no longer from
  `~/Library/Application Support`. Move an existing file there yourself.

## 0.3.0 - 2026-12-30

The first release of the `copy` fork with `move`, merged with upstream `cpx` 0.2.1.
Its tag is `copy-v0.3.0`; tags such as `v0.2.1` belong to upstream.

- Packages for Guix, Nix and Arch are under `packaging/`, and install the manual.
  Releases have static programs for Linux, a bill of materials and checksums, and
  `install.sh` checks them. There are no programs for macOS, where not all tests pass yet.

- **Breaking:** `copy` and `move` ask before they replace an existing file.
  `--yes` skips the question; `-f`, `-b`, `-u` and config files do not. Without a
  terminal, or under an agent or CI job, they exit with 2 before anything
  changes. Scripts and aliases that overwrite files need `--yes`.
- All questions come before the first write, go to stderr, and take Enter as no.
  Ctrl-C at a question stops at once. `-i` now only undoes `--yes`.
- `copy -n` also keeps existing files when copying symlinks, making links and
  copying pipes.
- `move` exits with 1 when you decline to replace a file.
- **Breaking:** exit codes tell failures apart: 2 for wrong usage, 3 for a missing
  file, 4 for a denied permission, 5 for a conflict and 143 after SIGTERM. Scripts
  that test for exactly 1 must change.
- **Breaking:** under an agent (`AI_AGENT` or `AGENT` set) or a CI job (`CI` true),
  output is JSON. `--json` and `--format json|jsonl|yaml|csv` ask for it anywhere.
- **Breaking:** `move schema` and `move describe`, and the same for `copy`, are
  commands. Write `./schema` for a file of that name.
- Errors have a code and a hint. Messages such as "created 2 symbolic links" and
  the files that `move -n -v` keeps now go to stderr, with a tag such as `[OK]`.
- Control characters in file names are escaped in text output.
- Added `--dry-run`, `--fields`, `--quiet`, `--color`, `--no-color`,
  `--absolute-time` and `--print0`.
- Colors come from the Steelbore themes: `--theme`, `[theme] name` in the config
  file, `SPACECRAFT_THEME`, or the theme that the system declares. The progress
  bar follows the theme unless `[progress.color]` names a color.
- Added `--accessible`, `SPACECRAFT_A11Y` and `[accessibility] enabled` for screen
  readers: plain progress lines, and words instead of symbols. `NO_COLOR` and
  `TERM=dumb` turn it on in a terminal; `--no-accessible` turns it off.
- `--help` has examples, and `--version` names the maintainer and the project.
- Updated dependencies with known vulnerabilities and removed two unused ones.
- Added `COMPLIANCE.md`, `SECURITY.md` and `SKILL.md`.
- `-p`, `-s`, `-b` and `--reflink` take their optional value only with `=`,
  as in `-p=all`.
- Fixed data loss that upstream 0.2.1 still has: `copy link target` turned the
  target into a link to itself, and `copy link link` deleted the link.
- `copy -b` makes a backup also when a link or a named pipe replaces a file.
  Before, the old file was lost.
- `copy -b` onto a symbolic link replaces the link. Before, the link went to the
  backup name, and the copy was refused.
- Access control lists and extended attributes are copied through symbolic links.
  Before, copying onto a link failed after the content was written, and copying
  from a link with `-L` left them out without a message.
- When the copy of a file fails, `-a` and `-p=links` leave its other hard links at
  the destination alone. Before, they were deleted or linked to the old file.
- `move --yes` with several sources stops when the destination is no longer a
  directory. Before, the files could replace each other.
- `copy --resume` compares the content of files of the same size. Before, a file
  that was not older than the source counted as copied. Resuming now reads the
  files that are already there, which takes longer.
- `copy pipe file` copies what comes out of a named pipe, and Ctrl-C stops a copy
  that waits for one. Asking twice to stop ends the program at once.
- `copy -r` fails when a file is in the way of an empty directory, `-r -s` and
  `-r -l` also link named pipes, sockets and devices, and `--attributes-only` no
  longer gives a directory the mode of a file.
- The oldest Rust version that builds the programs is 1.88, not 1.85.
- `copy -r` left out a directory that it could not read, and reported success. It
  copies the rest now and fails, also with `--dry-run`.
- With `-L`, a broken link or a link that leads back to its own directory no
  longer stops the whole copy. The rest is copied, and the copy fails.
- `ignore` lists directories now, in place of `jwalk`, which is unmaintained.
- Added `--verify`, which reads each copy and its source again and compares
  checksums: XXH3, or with an installed program MD5, SHA-1, SHA-2, SHA-3, BLAKE2b,
  BLAKE3, SM3 or XXH64/128. When they differ, `move` keeps the source, and `copy`
  leaves an existing file as it was. `--chksum` is another name for it.
  A replaced file keeps its owner, access rules and extended attributes. If that
  is not possible, it is not replaced. A warning names files with other hard links.
- `move` to another file system waits until the storage has the copy before it
  removes the source, so a power failure cannot lose both. This takes longer.
- `move` to another file system removes only what it copied. A file that changes
  or appears meanwhile stays in the source, and `move` says so and fails. With
  `--exclude` it also compares type and length now, not only the name.
- The repository moved to <https://github.com/Spacecraft-Software/copy>. The old
  address leads there.
- `spacecraft` is the default branch now. The install commands took the code of
  upstream before.
- `install.sh` changes nothing when a program is missing from the release.
- A failed backup or destination removal now stops that file's copy.
- A recursive copy that leaves out a socket or device node, a POSIX ACL that
  cannot be preserved, and a failing sparse-file probe no longer end in success.
- `copy dir1 dir2 dest` without `-r` is refused, as it is for one directory.
- `move -t DIR SOURCE` works with a single source.
- `move` refuses to move a file onto itself (also through a symlink or hard
  link), over its own backup source, into itself or over a directory that
  contains it, and onto a file it has just moved.
- `move` across filesystems no longer replaces a non-empty directory, no longer
  removes sources holding sockets or device nodes, and leaves an existing
  target in place until the new copy is complete.

## 0.2.1 - 2026-09-23

- Build fix for 32-bit glibc targets (armv7-unknown-linux-gnueabihf): the
  sparse-file seek used `lseek` with a 64-bit offset where `off_t` is 32 bits.
  CI now type-checks that target. No behaviour change on other platforms.

## 0.2.0 - 2026-09-23

### Performance
- Planning was O(n²) in the number of files in 0.1.4 (the rust tree took 78 s,
  the linux tree 154 s, 200k files never finished); it is linear now. Metadata lookups and exclude
  matching run on the walker's thread pool and excluded directories are pruned.
- Copies are scheduled largest-first across all workers: linux tree at -j16
  439 ms -> 240 ms, rust tree 163 ms -> 141 ms (tmpfs, warm cache).
- One `copy_file_range` per regular file; sparse files are copied hole-for-hole.

### New options
- `-v/--verbose`, `-u/--update`, `-a/--archive`, `-n/--no-clobber`, `-R` as an
  alias of `-r`. `-t DIR` now works with a single source (#16).
- Files of 64 MiB and more get their own progress bar under the overall one (#6).
- `-p`, `-s`, `-b` and `--reflink` take their optional value only with `=`
  (`-p=all`, `-s=relative`), so `cpx -p a b` no longer swallows a path.

### Fixes
- Copying a file onto itself, onto a symlink to itself or onto a hard link of
  itself truncated the source; refused now. `--backup=simple a~ a` destroyed
  the source; refused now. `--backup=numbered` failed on bare file names.
- Copying through a dangling destination symlink created its target; `cpx -r dir dir`
  copied a directory into itself; a FIFO inside a recursive copy hung forever;
  non-UTF-8 file names panicked; `--link` on a symlink source created nothing.
- `--preserve=links` raced against the parallel copy; links are now resolved on
  the plan and created after the copy phase.
- Directory modes and timestamps are preserved (deepest first), including for
  the directories `--parents` creates; POSIX ACLs travel with `--preserve=mode`;
  new files get the source mode & ~umask like GNU cp; xattrs are applied before
  the mode is narrowed.
- Existing destination symlinks are replaced; `--attributes-only` creates a
  missing destination and never replaces a file with a symlink; procfs/sysfs
  files that report size 0 are copied with their content; `cpx -r dir/. dest`
  copies the contents; declining an `-i` prompt exits 1.
- `preserve = "none"` / `"default"` in the config were not recognised.
- Builds on macOS (#1) and macOS binaries are part of the release; the unit
  and integration tests pass in CI there, but cpx has not been functionally
  tested on real macOS hardware yet.
- Integration tests no longer pick up the developer's own config (#14) and no
  longer race on the process working directory.

### Testing
- All 68 GNU coreutils `cp` tests are ported under `tests/gnu` and run in CI
  (49 pass, 10 documented differences, 9 skipped). See docs/gnu-compat.md.

## 0.1.4 and earlier

See the GitHub releases page.
