// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every case that once destroyed data must be refused, for `copy` and `move`,
//! with a non-zero exit code and both files intact (PRD R-104 and R-105).

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use tempfile::TempDir;

fn run(binary: &str, dir: &Path, args: &[&str]) -> bool {
    let mut command = match binary {
        "copy" => cargo_bin_cmd!("copy"),
        _ => cargo_bin_cmd!("move"),
    };
    command
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(dir)
        // Agreeing to overwrite must not switch these refusals off.
        .arg("--yes")
        .args(args)
        .output()
        .expect("binary runs")
        .status
        .success()
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_else(|error| format!("<{error}>"))
}

fn is_link(dir: &Path, name: &str) -> bool {
    fs::symlink_metadata(dir.join(name)).is_ok_and(|meta| meta.is_symlink())
}

/// A directory holding file `b`, symlink `link` to it and hard link `hard`.
fn fixture() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    fs::write(dir.path().join("b"), "B").expect("write");
    symlink("b", dir.path().join("link")).expect("symlink");
    fs::hard_link(dir.path().join("b"), dir.path().join("hard")).expect("hard link");
    dir
}

#[test]
fn a_file_is_never_overwritten_with_itself() {
    // Verifies: CPY-SRS-033
    let cases: [[&str; 2]; 7] = [
        ["b", "b"],
        ["b", "link"],
        ["link", "b"],
        ["b", "hard"],
        ["hard", "b"],
        ["link", "link"],
        ["link", "./link"],
    ];
    for binary in ["copy", "move"] {
        for args in cases {
            let dir = fixture();
            let path = dir.path();
            assert!(!run(binary, path, &args), "{binary} {args:?} succeeded");
            assert_eq!(read(path, "b"), "B", "{binary} {args:?}");
            assert_eq!(read(path, "hard"), "B", "{binary} {args:?}");
            assert_eq!(read(path, "link"), "B", "{binary} {args:?}");
            assert!(is_link(path, "link"), "{binary} {args:?}");
        }
    }
}

#[test]
fn a_backup_never_overwrites_the_source() {
    // Verifies: CPY-SRS-035
    for binary in ["copy", "move"] {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path();
        fs::write(path.join("d~"), "NEW").expect("write");
        fs::write(path.join("d"), "OLD").expect("write");

        assert!(
            !run(binary, path, &["--backup=simple", "d~", "d"]),
            "{binary}"
        );
        assert_eq!(read(path, "d~"), "NEW", "{binary}");
        assert_eq!(read(path, "d"), "OLD", "{binary}");
    }
}

#[test]
fn move_never_removes_a_directory_that_contains_the_source() {
    // Verifies: CPY-SRS-036
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("x/a/a")).expect("mkdir");
    fs::write(path.join("x/a/a/payload"), "P").expect("write");

    // `--exclude` forces the copy fallback even on one filesystem.
    assert!(!run("move", path, &["-e", "*.log", "x/a/a", "x"]));
    assert_eq!(read(path, "x/a/a/payload"), "P");
}

#[test]
fn move_does_not_replace_a_non_empty_directory() {
    // Verifies: CPY-SRS-037
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("tree")).expect("mkdir");
    fs::create_dir_all(path.join("dst/tree")).expect("mkdir");
    fs::write(path.join("tree/new"), "N").expect("write");
    fs::write(path.join("dst/tree/precious"), "K").expect("write");

    assert!(!run("move", path, &["-e", "*.log", "tree", "dst"]));
    assert_eq!(read(path, "tree/new"), "N");
    assert_eq!(read(path, "dst/tree/precious"), "K");
    let leftovers = fs::read_dir(path.join("dst")).expect("read dir").count();
    assert_eq!(leftovers, 1, "staging directory left behind");
}

#[test]
fn move_keeps_a_socket_it_cannot_copy() {
    // Verifies: CPY-SRS-023
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    let _socket = std::os::unix::net::UnixListener::bind(path.join("tree/sock")).expect("bind");

    assert!(!run("move", path, &["-e", "*.log", "tree", "moved"]));
    assert!(path.join("tree/sock").exists());
}

#[test]
fn move_does_not_overwrite_a_file_it_just_moved() {
    // Verifies: CPY-SRS-038
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    for sub in ["x", "y", "d"] {
        fs::create_dir(path.join(sub)).expect("mkdir");
    }
    fs::write(path.join("x/f"), "X").expect("write");
    fs::write(path.join("y/f"), "Y").expect("write");

    assert!(!run("move", path, &["x/f", "y/f", "d"]));
    assert_eq!(read(path, "d/f"), "X");
    assert_eq!(read(path, "y/f"), "Y");
}

#[test]
fn a_recursive_copy_that_leaves_out_a_socket_fails() {
    // Verifies: CPY-SRS-040
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    fs::write(path.join("tree/f"), "F").expect("write");
    let _socket = std::os::unix::net::UnixListener::bind(path.join("tree/sock")).expect("bind");

    assert!(!run("copy", path, &["-r", "tree", "out"]));
    assert_eq!(read(path, "out/tree/f"), "F", "the rest is still copied");
}

/// The files in a directory that cannot be read were left out, and the exit
/// code was 0. The superuser can read everything, so there it proves nothing.
#[test]
fn a_recursive_copy_that_cannot_read_a_directory_fails() {
    // Verifies: CPY-SRS-039, CPY-SRS-040
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("tree/locked")).expect("mkdir");
    fs::write(path.join("tree/locked/g"), "G").expect("write");
    fs::write(path.join("tree/f"), "F").expect("write");
    let locked = path.join("tree/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    if fs::read_dir(&locked).is_ok() {
        return;
    }

    let is_copied = run("copy", path, &["-r", "tree", "out"]);
    let is_promised = run("copy", path, &["-r", "--dry-run", "tree", "new"]);
    let is_excluded = run("copy", path, &["-r", "-e", "locked", "tree", "less"]);
    // Or else the directory cannot be removed.
    for name in ["tree/locked", "out/tree/locked"] {
        let _ = fs::set_permissions(path.join(name), fs::Permissions::from_mode(0o755));
    }
    assert!(!is_copied);
    assert!(!is_promised);
    assert!(is_excluded, "an excluded directory is not opened");
    assert_eq!(read(path, "out/tree/f"), "F", "the rest is still copied");
}

#[test]
fn a_link_that_cannot_be_followed_does_not_stop_the_others() {
    // Verifies: CPY-SRS-011, CPY-SRS-039, CPY-SRS-040
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("tree/sub")).expect("mkdir");
    fs::write(path.join("tree/sub/f"), "F").expect("write");
    symlink("..", path.join("tree/sub/loop")).expect("symlink");
    symlink("missing", path.join("tree/broken")).expect("symlink");
    symlink("sub/f", path.join("tree/link")).expect("symlink");

    assert!(!run("copy", path, &["-r", "-L", "tree", "out"]));
    assert_eq!(read(path, "out/tree/sub/f"), "F");
    assert_eq!(read(path, "out/tree/link"), "F");
    assert!(!is_link(path, "out/tree/link"));

    let without = ["-r", "-L", "-e", "loop", "-e", "broken", "tree", "less"];
    assert!(run("copy", path, &without));
}

/// The error of the only file hid the one of the link.
#[test]
fn every_item_that_failed_is_named() {
    // Verifies: CPY-SRS-040
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    fs::write(path.join("tree/f"), "F").expect("write");
    symlink("missing", path.join("tree/broken")).expect("symlink");
    fs::create_dir_all(path.join("out/tree/f")).expect("mkdir");

    let output = cargo_bin_cmd!("copy")
        .args(["-r", "-L", "--yes", "tree", "out"])
        .env("HOME", path)
        .env("XDG_CONFIG_HOME", path)
        .current_dir(path)
        .output()
        .expect("copy runs");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(message.contains("tree/broken"), "{message}");
    assert!(message.contains("tree/f"), "{message}");
}

/// The library that lists a tree leaves these out unless told otherwise.
#[test]
fn hidden_and_ignored_files_are_copied() {
    // Verifies: CPY-SRS-005
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("tree/.git/info")).expect("mkdir");
    fs::write(path.join("tree/.git/info/exclude"), "*").expect("write");
    for name in [".gitignore", ".ignore", ".rgignore", ".hidden", "f"] {
        fs::write(path.join("tree").join(name), "*").expect("write");
    }

    assert!(run("copy", path, &["-r", "tree", "out"]));
    for name in [".gitignore", ".ignore", ".rgignore", ".hidden", "f"] {
        assert_eq!(read(path, &format!("out/tree/{name}")), "*");
    }
    assert_eq!(read(path, "out/tree/.git/info/exclude"), "*");
}

/// To the library that lists a tree, `-` means standard input.
#[test]
fn a_directory_can_be_named_like_standard_input() {
    // Verifies: CPY-SRS-005, CPY-SRS-006
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("-/sub")).expect("mkdir");
    fs::write(path.join("-/sub/f"), "F").expect("write");
    fs::write(path.join("-/no"), "N").expect("write");

    assert!(run("copy", path, &["-r", "-e", "no", "-", "out"]));
    assert_eq!(read(path, "out/-/sub/f"), "F");
    assert!(!path.join("out/-/no").exists());
}

/// `d` leads through `s` to a directory, so moving `s` breaks it. The files
/// after it were renamed onto `d` itself, each replacing the one before.
#[test]
fn move_stops_when_the_destination_is_no_longer_a_directory() {
    // Verifies: CPY-SRS-038
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("e")).expect("mkdir");
    symlink("e", path.join("s")).expect("symlink");
    symlink("s", path.join("d")).expect("symlink");
    fs::write(path.join("f"), "F").expect("write");
    fs::write(path.join("g"), "G").expect("write");

    assert!(!run("move", path, &["s", "f", "g", "d"]));
    assert_eq!(read(path, "f"), "F");
    assert_eq!(read(path, "g"), "G");
}

/// `-b` made no backup when something other than a regular file was copied.
#[test]
fn a_link_or_pipe_that_replaces_a_file_leaves_a_backup() {
    // Verifies: CPY-SRS-034
    for (options, source) in [
        ("-b", "link"),
        ("-rb", "pipe"),
        ("-lb", "source"),
        ("-bs=absolute", "source"),
    ] {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path();
        fs::write(path.join("source"), "NEW").expect("write");
        symlink("source", path.join("link")).expect("symlink");
        nix::unistd::mkfifo(&path.join("pipe"), nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
        fs::write(path.join("d"), "OLD").expect("write");

        let options = options.replace("-bs=", "-b -s=");
        let mut args: Vec<&str> = options.split(' ').collect();
        args.extend([source, "d"]);
        assert!(run("copy", path, &args), "{args:?}");
        assert_eq!(read(path, "d~"), "OLD", "{args:?}");
    }
}

/// With `--preserve=links`, the second name of a file is made as a link.
#[test]
fn a_backup_does_not_take_a_directory_away() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir_all(path.join("s")).expect("mkdir");
    fs::write(path.join("s/x"), "X").expect("write");
    fs::hard_link(path.join("s/x"), path.join("s/y")).expect("link");
    for name in ["x", "y"] {
        fs::create_dir_all(path.join("d/s").join(name)).expect("mkdir");
        fs::write(path.join("d/s").join(name).join("z"), "Z").expect("write");
    }

    let mut command = cargo_bin_cmd!("copy");
    command
        .args(["-r", "-b", "-p=links", "s", "d"])
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(path)
        .assert()
        .failure();
    assert_eq!(read(path, "d/s/x/z"), "Z");
    assert_eq!(read(path, "d/s/y/z"), "Z");
}

/// All of these ended in success, with nothing or the wrong thing copied.
#[test]
fn success_means_that_the_copy_is_there() {
    // Verifies: CPY-SRS-007, CPY-SRS-040
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("empty")).expect("mkdir");
    fs::create_dir_all(path.join("d")).expect("mkdir");
    fs::write(path.join("d/empty"), "a file in the way").expect("write");
    assert!(!run("copy", path, &["-r", "empty", "d"]));
    assert_eq!(read(path, "d/empty"), "a file in the way");

    nix::unistd::mkfifo(&path.join("pipe"), nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
    assert!(run("copy", path, &["-r", "-s=absolute", "pipe", "p"]));
    assert!(is_link(path, "p"));

    // Same size, and the wrong one is the newer.
    fs::write(path.join("a"), "right").expect("write");
    fs::write(path.join("b"), "wrong").expect("write");
    assert!(run("copy", path, &["--resume", "a", "b"]));
    assert_eq!(read(path, "b"), "right");

    // The directory got the mode of the file, and could not be entered.
    fs::create_dir(path.join("d/a")).expect("mkdir");
    assert!(!run("copy", path, &["--attributes-only", "a", "d"]));
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &fs::metadata(path.join("d/a"))
            .expect("metadata")
            .permissions(),
    );
    assert_eq!(mode & 0o700, 0o700);
}

#[test]
fn a_backup_of_a_link_is_followed_by_the_copy() {
    // Verifies: CPY-SRS-034
    // The link went to the backup name, and then the copy was refused.
    for option in ["-b", "-b=numbered"] {
        let dir = TempDir::new().unwrap();
        let path = dir.path();
        fs::write(path.join("a"), "new").unwrap();
        fs::write(path.join("old"), "old").unwrap();
        std::os::unix::fs::symlink("old", path.join("link")).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_copy"))
            .args(["--no-config", "--yes", option, "a", "link"])
            .current_dir(path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fs::read_to_string(path.join("link")).unwrap(), "new");
        assert_eq!(fs::read_to_string(path.join("old")).unwrap(), "old");
    }
}

#[test]
fn a_failed_copy_leaves_the_other_names_of_the_file_alone() {
    // Verifies: CPY-SRS-077
    // The second name was replaced by a link to what was at the first one, or
    // deleted if nothing was there.
    for is_first_there in [true, false] {
        let dir = TempDir::new().unwrap();
        let path = dir.path();
        fs::create_dir_all(path.join("s")).unwrap();
        fs::create_dir_all(path.join("d/s")).unwrap();
        fs::write(path.join("s/a"), "new").unwrap();
        fs::hard_link(path.join("s/a"), path.join("s/b")).unwrap();
        fs::write(path.join("s/c"), "other").unwrap();
        fs::set_permissions(path.join("s/a"), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(path.join("s/a")).is_ok() {
            return; // Nothing is unreadable for the superuser.
        }
        // Which name is first depends on the order in the directory.
        for name in ["a", "b"] {
            fs::write(path.join("d/s").join(name), name).unwrap();
        }
        if !is_first_there {
            fs::remove_file(path.join("d/s/a")).unwrap();
        }
        assert!(!run("copy", path, &["-r", "-p=links", "s", "d"]));
        if is_first_there {
            assert_eq!(read(path, "d/s/a"), "a");
        }
        assert_eq!(read(path, "d/s/b"), "b");
        assert_eq!(read(path, "d/s/c"), "other");
    }
}
