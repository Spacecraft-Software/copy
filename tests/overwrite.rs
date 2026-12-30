// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! An existing file is never replaced without a "yes" at the prompt or `--yes`
//! (PRD R-501), for `copy` and for `move`.

use nix::pty::openpty;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;
use tempfile::TempDir;

const BOTH: [&str; 2] = ["copy", "move"];

fn command(binary: &str, dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(match binary {
        "copy" => env!("CARGO_BIN_EXE_copy"),
        _ => env!("CARGO_BIN_EXE_move"),
    });
    command
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .env_remove("AI_AGENT")
        .env_remove("AGENT")
        .env_remove("CI")
        .current_dir(dir)
        .args(args);
    command
}

/// Run with no terminal.
fn piped(binary: &str, dir: &Path, args: &[&str]) -> Output {
    let mut command = command(binary, dir, args);
    command.stdin(Stdio::null()).output().expect("binary runs")
}

/// Run on a pseudo-terminal, typing `keys`. Returns the exit code and what was
/// shown on the terminal, which includes stderr but not stdout.
fn typed(mut command: Command, keys: &str) -> (Option<i32>, String) {
    let pty = openpty(None, None).expect("pty");
    let mut screen = File::from(pty.master);
    let terminal = File::from(pty.slave);
    command
        .stdin(terminal.try_clone().expect("clone"))
        .stderr(terminal)
        .stdout(Stdio::null());
    let mut child = command.spawn().expect("binary runs");
    drop(command); // Holds the terminal open, which would block the read below.
    screen.write_all(keys.as_bytes()).expect("type");
    let mut shown = Vec::new();
    // Linux reports EIO, not end of file, once the child has closed the terminal.
    let _ = screen.read_to_end(&mut shown);
    let status = child.wait().expect("wait");
    (status.code(), String::from_utf8_lossy(&shown).into_owned())
}

fn ask(binary: &str, dir: &Path, args: &[&str], keys: &str) -> (Option<i32>, String) {
    typed(command(binary, dir, args), keys)
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_else(|error| format!("<{error}>"))
}

/// Files `a` (new) and `b` (old).
fn fixture() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    fs::write(dir.path().join("a"), "new").expect("write");
    fs::write(dir.path().join("b"), "old").expect("write");
    dir
}

#[test]
fn without_a_terminal_nothing_is_overwritten() {
    // Verifies: CPY-SRS-025
    let option_sets: [&[&str]; 6] = [&[], &["-f"], &["-u"], &["-b"], &["-i"], &["-i", "--yes"]];
    for binary in BOTH {
        for options in option_sets {
            let dir = fixture();
            // -u needs a source that is newer than the destination.
            let old = filetime::FileTime::from_unix_time(1, 0);
            filetime::set_file_mtime(dir.path().join("b"), old).expect("mtime");
            let output = piped(binary, dir.path(), &[options, &["a", "b"]].concat());
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(2), "{binary} {options:?}");
            assert!(errors.contains("--yes"), "{binary} {options:?}: {errors}");
            assert!(output.stdout.is_empty(), "{binary} {options:?}");
            assert_eq!(read(dir.path(), "a"), "new", "{binary} {options:?}");
            assert_eq!(read(dir.path(), "b"), "old", "{binary} {options:?}");
            assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 2);
        }
    }
}

#[test]
fn yes_overwrites_without_asking() {
    // Verifies: CPY-SRS-028
    for binary in BOTH {
        let dir = fixture();
        let output = piped(binary, dir.path(), &["--yes", "a", "b"]);
        assert!(output.status.success(), "{binary}");
        assert_eq!(read(dir.path(), "b"), "new", "{binary}");
    }
}

#[test]
fn accessible_mode_asks_in_words() {
    // Verifies: CPY-SRS-055
    for binary in BOTH {
        for (keys, code, content) in [("y\n", Some(0), "new"), ("\n", Some(1), "old")] {
            let dir = fixture();
            let (exit, shown) = ask(binary, dir.path(), &["--accessible", "a", "b"], keys);
            assert_eq!(exit, code, "{binary}: {shown}");
            assert_eq!(read(dir.path(), "b"), content, "{binary}");
            let question = "overwrite 'b'? Type y for yes. Press Enter for no: ";
            assert!(shown.contains(question), "{binary}: {shown}");
            assert!(!shown.contains('\x1b') && !shown.contains('█'), "{shown}");
        }
    }
}

#[test]
fn only_yes_at_the_prompt_overwrites() {
    // Verifies: CPY-SRS-026, CPY-SRS-027
    let answers = [
        ("y\n", Some(0), "new"),
        ("YES\n", Some(0), "new"),
        ("\n", Some(1), "old"),
        ("n\n", Some(1), "old"),
        ("yep\n", Some(1), "old"),
        ("\x04", Some(1), "old"), // Ctrl-D, end of input
    ];
    for binary in BOTH {
        for options in [&[][..], &["-f"], &["-i", "--yes"]] {
            for (keys, code, content) in answers {
                let dir = fixture();
                let args = [options, &["a", "b"]].concat();
                let (status, shown) = ask(binary, dir.path(), &args, keys);
                assert_eq!(status, code, "{binary} {args:?} {keys:?}: {shown}");
                assert_eq!(read(dir.path(), "b"), content, "{binary} {keys:?}");
                assert!(shown.contains("overwrite 'b'? [y/N]"), "{shown}");
                if content == "old" {
                    assert_eq!(read(dir.path(), "a"), "new", "{binary} {keys:?}");
                }
            }
        }
    }
}

#[test]
fn an_agent_or_ci_job_is_never_asked() {
    // Verifies: CPY-SRS-032
    let variables = [
        ("AI_AGENT", "claude-code_2-1-218_agent"),
        ("AGENT", "goose"),
        ("CI", "true"),
    ];
    for binary in BOTH {
        for (name, value) in variables {
            let dir = fixture();
            let mut command = command(binary, dir.path(), &["a", "b"]);
            command.env(name, value);
            let (status, shown) = typed(command, "y\n");
            assert_eq!(status, Some(2), "{binary} {name}: {shown}");
            assert_eq!(read(dir.path(), "b"), "old", "{binary} {name}");
        }
    }
}

#[test]
fn ctrl_c_at_the_prompt_stops_at_once() {
    for binary in BOTH {
        let dir = fixture();
        let pty = openpty(None, None).expect("pty");
        let terminal = File::from(pty.slave);
        let mut child = command(binary, dir.path(), &["a", "b"])
            .stdin(terminal.try_clone().expect("clone"))
            .stderr(terminal)
            .spawn()
            .expect("binary runs");
        // The prompt on screen proves that the signal handler is in place.
        let mut screen = File::from(pty.master);
        let mut shown = Vec::new();
        while !shown.ends_with(b"[y/N] ") {
            let mut byte = [0];
            screen.read_exact(&mut byte).expect("prompt");
            shown.push(byte[0]);
        }
        let pid = child.id().to_string();
        let killed = Command::new("kill").args(["-INT", &pid]).status();
        assert!(killed.expect("kill runs").success());
        let mut status = None;
        for _ in 0..100 {
            status = child.try_wait().expect("wait");
            if status.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        assert_eq!(status.and_then(|s| s.code()), Some(130), "{binary}");
        assert_eq!(read(dir.path(), "b"), "old", "{binary}");
    }
}

#[test]
fn no_config_key_skips_the_question() {
    // Verifies: CPY-SRS-030
    for binary in BOTH {
        let dir = fixture();
        fs::write(
            dir.path().join("c.toml"),
            "[copy]\nforce = true\ninteractive = false\n",
        )
        .expect("write");
        let output = piped(binary, dir.path(), &["--config", "c.toml", "a", "b"]);
        assert_eq!(output.status.code(), Some(2), "{binary}");
        assert_eq!(read(dir.path(), "b"), "old", "{binary}");
    }
}

/// `src/{one,two,three}` and `dst/src/{one,two}`.
fn trees() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    fs::create_dir_all(dir.path().join("dst/src")).expect("mkdir");
    for name in ["one", "two", "three"] {
        fs::write(dir.path().join("src").join(name), "new").expect("write");
    }
    for name in ["one", "two"] {
        fs::write(dir.path().join("dst/src").join(name), "old").expect("write");
    }
    dir
}

#[test]
fn a_merge_asks_about_each_file_and_copies_the_rest() {
    // Verifies: CPY-SRS-026
    let dir = trees();
    // Asked in path order: "one", then "two".
    let (status, shown) = ask("copy", dir.path(), &["-r", "src", "dst"], "y\nn\n");
    assert_eq!(status, Some(1), "{shown}");
    assert_eq!(shown.matches("overwrite").count(), 2, "{shown}");
    assert_eq!(read(dir.path(), "dst/src/one"), "new");
    assert_eq!(read(dir.path(), "dst/src/two"), "old");
    assert_eq!(read(dir.path(), "dst/src/three"), "new");
}

#[test]
fn a_refused_merge_changes_nothing() {
    // Verifies: CPY-SRS-025
    let dir = trees();
    let output = piped("copy", dir.path(), &["-r", "src", "dst"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(read(dir.path(), "dst/src/one"), "old");
    assert!(!dir.path().join("dst/src/three").exists());
}

#[test]
fn a_refused_move_of_several_files_moves_none() {
    let dir = trees();
    let output = piped("move", dir.path(), &["src/three", "src/one", "dst/src"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(dir.path().join("src/three").exists());
    assert_eq!(read(dir.path(), "dst/src/one"), "old");
}

#[test]
fn links_and_pipes_do_not_replace_files_either() {
    let cases: [&[&str]; 6] = [
        &["link", "b"],
        &["-s", "a", "b"],
        &["-l", "-f", "a", "b"],
        &["--remove-destination", "a", "b"],
        &["-a", "tree", "dst"],
        &["-r", "pipes", "dst"],
    ];
    for args in cases {
        let dir = fixture();
        let path = dir.path();
        symlink("a", path.join("link")).expect("symlink");
        for name in ["tree", "pipes", "dst/tree", "dst/pipes"] {
            fs::create_dir_all(path.join(name)).expect("mkdir");
        }
        // Two names for one file: the second is made as a link after the copy.
        fs::write(path.join("tree/x"), "new").expect("write");
        fs::hard_link(path.join("tree/x"), path.join("tree/y")).expect("link");
        fs::write(path.join("dst/tree/y"), "old").expect("write");
        let made = Command::new("mkfifo").arg(path.join("pipes/p")).status();
        assert!(made.expect("mkfifo runs").success());
        fs::write(path.join("dst/pipes/p"), "old").expect("write");

        let output = piped("copy", path, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        for name in ["b", "dst/tree/y", "dst/pipes/p"] {
            assert_eq!(read(path, name), "old", "{args:?} {name}");
        }
    }
}

#[test]
fn no_clobber_keeps_every_kind_of_file_silently() {
    // Verifies: CPY-SRS-029
    let cases: [&[&str]; 4] = [
        &["a", "b"],
        &["link", "b"],
        &["-s", "a", "b"],
        &["-l", "a", "b"],
    ];
    for args in cases {
        for extra in [&["-n"][..], &["-n", "--yes"]] {
            let dir = fixture();
            symlink("a", dir.path().join("link")).expect("symlink");
            let output = piped("copy", dir.path(), &[extra, args].concat());
            assert!(output.status.success(), "{extra:?} {args:?}");
            assert_eq!(read(dir.path(), "b"), "old", "{extra:?} {args:?}");
            let kept = fs::symlink_metadata(dir.path().join("b")).expect("stat");
            assert!(kept.is_file(), "{extra:?} {args:?}");
        }
    }
}

#[test]
fn nothing_is_asked_when_nothing_is_replaced() {
    let cases: [&[&str]; 4] = [
        &["a", "c"],
        &["a", "/dev/null"],
        &["-r", "tree", "dst"],
        &["--attributes-only", "a", "b"],
    ];
    for args in cases {
        let dir = fixture();
        fs::create_dir_all(dir.path().join("tree")).expect("mkdir");
        fs::create_dir_all(dir.path().join("dst/tree")).expect("mkdir");
        fs::write(dir.path().join("tree/x"), "new").expect("write");
        let output = piped("copy", dir.path(), &[&["--no-config"], args].concat());
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?}: {errors}");
        assert_eq!(read(dir.path(), "b"), "old", "{args:?}");
    }
}

#[test]
fn the_prompt_names_a_backup_that_would_be_lost() {
    for binary in BOTH {
        let dir = fixture();
        fs::write(dir.path().join("b~"), "older").expect("write");
        let args = ["--backup=simple", "a", "b"];
        let (status, shown) = ask(binary, dir.path(), &args, "n\n");
        assert_eq!(status, Some(1), "{binary}: {shown}");
        assert!(shown.contains("older backup 'b~'"), "{binary}: {shown}");
        assert_eq!(read(dir.path(), "b~"), "older", "{binary}");
    }
}

#[test]
fn a_file_name_cannot_forge_the_prompt() {
    // Verifies: CPY-SRS-048
    let dir = fixture();
    let name = "b\r\x1b[2Koverwrite 'x";
    fs::write(dir.path().join(name), "old").expect("write");
    let (_, shown) = ask("copy", dir.path(), &["a", name], "n\n");
    assert!(shown.contains(r"b\r\u{1b}[2K"), "{shown:?}");
    assert!(!shown.contains('\x1b'), "{shown:?}");
}

/// With `--preserve=links` the second name of a file is replaced by a link to
/// the first copy, even where it is already a hard link to the source.
#[test]
fn replacing_a_name_with_a_preserved_link_is_asked_about_first() {
    let args = ["--preserve=links", "src/a", "src/b", "dst"];
    let setup = || {
        let dir = TempDir::new().expect("temp dir");
        fs::create_dir(dir.path().join("src")).expect("mkdir");
        fs::create_dir(dir.path().join("dst")).expect("mkdir");
        fs::write(dir.path().join("src/a"), "data").expect("write");
        for name in ["src/b", "dst/b"] {
            fs::hard_link(dir.path().join("src/a"), dir.path().join(name)).expect("link");
        }
        dir
    };
    let same = |dir: &TempDir, a: &str, b: &str| {
        let inode = |name: &str| fs::metadata(dir.path().join(name)).expect("stat").ino();
        inode(a) == inode(b)
    };

    let dir = setup();
    let output = piped("copy", dir.path(), &args);
    assert_eq!(output.status.code(), Some(2));
    assert!(!dir.path().join("dst/a").exists());

    let dir = setup();
    let (status, shown) = ask("copy", dir.path(), &args, "y\n");
    assert_eq!(status, Some(0), "{shown}");
    assert!(same(&dir, "dst/a", "dst/b"));

    let dir = setup();
    let (status, shown) = ask("copy", dir.path(), &args, "n\n");
    assert_eq!(status, Some(1), "{shown}");
    assert!(dir.path().join("dst/a").exists());
    assert!(same(&dir, "src/b", "dst/b"));
}
