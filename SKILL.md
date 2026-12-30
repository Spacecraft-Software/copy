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
| `copy schema`, `move schema` | Describe every command, option and output field as JSON Schema |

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
- `--verify` compares checksums before a copy replaces anything, with XXH3. `--verify=sha256` and
  others need a program of the system; without it the command exits with 2 and
  names the algorithms that can be used.
- `--no-config` ignores the user's configuration files, for a predictable result.

## Output

An agent gets JSON without asking: the result on stdout, errors and messages on
stderr. Elsewhere, add `--json`.

- `--dry-run` lists every action and marks those with `"overwrites": true`. It
  changes nothing. It does not predict denied permissions.
- `-v` adds the list of actions to the result.
- `--fields files,bytes_total` limits the result to those fields.
- `--print0` prints exact destination paths for `xargs -0`.

An error looks like this. `hint` is a command that is safe to run:

```json
{"error":{"code":"NOT_FOUND","exit_code":3,"message":"source `a` does not exist","hint":"ls -la .","timestamp":"2026-12-30T10:00:00Z","command":"copy a b"}}
```

The one exception is code `INTERRUPTED`: its hint goes on with the same copy.

To copy a file named `schema`, `describe` or `config`, write `./schema`.

## Exit codes

| Code | Meaning | Do |
|---|---|---|
| 0 | Done, or skipped as asked | Go on |
| 1 | Another failure, or the user declined to replace a file | Read the error |
| 2 | Wrong usage, or `--yes` is needed. Nothing was changed | Fix the command |
| 3 | A file or directory does not exist | Check the path |
| 4 | Permission denied | Ask the user |
| 5 | Conflict, such as copying a file onto itself | Choose another destination |
| 130, 143 | Stopped by a signal | Use `copy --resume` to go on |

When several files are copied, the others are still copied after one fails; the
error lists the failures. Read [COMPLIANCE.md](COMPLIANCE.md) for the known gaps.
