// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every case that once destroyed data must be refused, for `copy` and `move`,
//! with a non-zero exit code and both files intact (PRD R-104 and R-105).

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use std::os::unix::fs::symlink;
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
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    let _socket = std::os::unix::net::UnixListener::bind(path.join("tree/sock")).expect("bind");

    assert!(!run("move", path, &["-e", "*.log", "tree", "moved"]));
    assert!(path.join("tree/sock").exists());
}

#[test]
fn move_does_not_overwrite_a_file_it_just_moved() {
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
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    fs::write(path.join("tree/f"), "F").expect("write");
    let _socket = std::os::unix::net::UnixListener::bind(path.join("tree/sock")).expect("bind");

    assert!(!run("copy", path, &["-r", "tree", "out"]));
    assert_eq!(read(path, "out/tree/f"), "F", "the rest is still copied");
}
