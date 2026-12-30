# GNU cp compatibility

`tests/gnu/` contains one script per test in the GNU coreutils `cp` test
suite, 70 scripts in all. Each is an independent reimplementation of the GNU test
against `copy`; run them with:

```bash
cargo build --release
PATH=target/release:$PATH tests/gnu/run.sh
```

The runner adds `--yes` to every `copy` and `move` call, because both ask before
they overwrite a file and GNU does not. To run one script by hand, add it
yourself.

A test exits 0 on pass, 77 when it must be skipped (needs root, SELinux, a
second filesystem, or an option copy does not have), and 1 on failure. The
names in `tests/gnu/expected-failures` are known differences from GNU cp
listed below; the runner reports them as `XFAIL` and fails CI only on an
unexpected failure or an unexpected pass.

Current state (Linux, non-root): 51 pass, 9 expected failures, 10 skipped.

## Intentional differences

| Test | Difference |
|------|------------|
| (all) | An existing file is replaced only after a yes at the prompt or with `--yes`. Without a terminal, or under an agent, the command exits with 2 and changes nothing. A declined `move` exits with 1. |
| (all) | Failures have different exit codes: 2 for wrong usage, 3 for a missing file, 4 for a denied permission and 5 for a conflict. GNU cp exits with 1 for all of them. |
| `link-heap.sh`, `link-preserve.sh`, `symlink-slash.sh` | `copy -r src dest` always creates `dest/src`, also when `dest` does not exist yet. GNU cp makes `dest` itself the copy in that case. This is documented copy behaviour ([#13](https://github.com/11happy/cpx/issues/13)); `copy -r src/. dest` copies the contents into `dest` like GNU. |
| `perm.sh`, `preserve-mode.sh`, `existing-perm-dir.sh`, `acl.sh` | With the default configuration (`[preserve] mode = "default"`) copy preserves mode, ownership and timestamps of every copied file and directory, including ACLs and the modes of destinations that already existed. GNU cp only does that with `-p`/`-a`. Set `mode = "none"` in the config for GNU behaviour. |
| `copy-i.sh` | Prompts need a terminal, so piped answers are not read. `-n` always wins over `-i`; GNU cp lets the last of the two on the command line win. |
| `preserve-link.sh` | With `-u`/`-n`, a file that is skipped because the destination is up to date is not used as the link target for its other hard links; GNU cp still links them to the existing destination. |
| `same-file.sh` | `copy --backup foo symlink-to-foo` is refused as "the same file"; GNU cp backs the symlink up and copies. Every other case in that test (which used to truncate or delete the source) now matches GNU. |

Not covered by a test but worth knowing: a symlink given on the command line
of a non-recursive copy is copied as a symlink (copy defaults to `-P`); GNU cp
follows it. Use `-L` or `-H` to follow.

## Skipped tests

| Test | Reason |
|------|--------|
| `capability.sh`, `preserve-gid.sh`, `special-bits.sh`, `cp-mv-enotsup-xattr.sh` | need root |
| `cp-a-selinux.sh`, `no-ctx.sh` | need SELinux |
| `debug.sh` | `--debug` is not implemented |
| `keep-directory-symlink.sh` | `--keep-directory-symlink`, `-T` and `--copy-contents` are not implemented |
| `trailing-slash.sh` | the GNU file is an empty placeholder |

## Options copy does not have

`-S`/`--suffix`, `-T`/`--no-target-directory`, `-d`, `-x`/`--one-file-system`,
`--sparse=WHEN` (holes are always preserved), `--no-preserve`,
`--copy-contents`, `--strip-trailing-slashes`, `--debug`, `-Z`/`--context`,
`--update=WHEN` (only `-u`), `--keep-directory-symlink`.
