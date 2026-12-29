---
name: copy
description: Copy and move files on Linux with the copy and move commands, faster replacements for cp and mv with parallel copying, resume, reflinks, exclude patterns and backups. Use when asked to copy, move, rename, back up or resume copying files or directories with these tools, or when copy or move exits with code 2 because a file already exists. Both refuse to overwrite without --yes when no terminal is present.
license: GPL-3.0-or-later
---

<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# copy and move

| Command | Does |
|---|---|
| `copy SOURCE... DEST` | Copy files. Directories need `-r`, or `-a` to keep all attributes |
| `move SOURCE... DEST` | Rename, or copy and then remove the source across file systems |
| `copy -t DIR SOURCE...` | Same, with the destination first; `move` has it too |
| `copy config show` | Print the active configuration |

## Overwriting

An existing file is replaced only after a yes at a prompt or with `--yes`. An
agent is never prompted: the command exits with 2, lists the files and changes
nothing.

1. Read the list of files in the error.
2. Ask the user before you add `--yes`, unless they already agreed to replace
   those files.
3. To keep the existing files instead, use `-n`. To keep a copy of each, add
   `-b=numbered` to `--yes`.

`-f`, `-u` and `-b` do not replace `--yes`.

## Useful options

- `--resume` skips files that are already copied. A partial file counts as an
  existing one, so replacing it needs `--yes`.
- `-e PATTERN` leaves out matching files.
- `-p=all` keeps mode, owner, times, links and extended attributes. The value
  needs the `=`.
- `--no-config` ignores the user's configuration files, for a predictable result.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Everything was done, or skipped as asked |
| 1 | Something failed, or the user declined to replace a file. Other files may have been copied |
| 2 | Wrong usage, or `--yes` is needed. Nothing was changed |
| 130 | Interrupted |

Output is plain text; there is no JSON output yet. Read
[COMPLIANCE.md](COMPLIANCE.md) for the known gaps.
