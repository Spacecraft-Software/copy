// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Copying what comes out of a named pipe, which may never come.

use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, mkfifo};
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tempfile::TempDir;

/// A named pipe `pipe` and a file `out`.
fn fixture() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    mkfifo(&dir.path().join("pipe"), nix::sys::stat::Mode::S_IRWXU).expect("mkfifo");
    fs::write(dir.path().join("out"), "old").expect("write");
    dir
}

fn copy_pipe(dir: &Path) -> Child {
    copy_pipe_with(dir, &["--yes"])
}

fn copy_pipe_with(dir: &Path, options: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_copy"))
        .args(options)
        .args(["pipe", "out"])
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("copy runs")
}

#[test]
fn the_data_of_a_pipe_is_copied() {
    // Verifies: CPY-SRS-014
    let dir = fixture();
    // More than the pipe holds, and in pieces with pauses between them.
    let piece = "0123456789".repeat(10_000);
    let mut child = copy_pipe(dir.path());
    let mut pipe = fs::File::options()
        .write(true)
        .open(dir.path().join("pipe"))
        .expect("open");
    for _ in 0..3 {
        std::io::Write::write_all(&mut pipe, piece.as_bytes()).expect("write");
        std::thread::sleep(Duration::from_millis(150));
    }
    drop(pipe);
    assert!(child.wait().expect("wait").success());
    let copied = fs::read_to_string(dir.path().join("out")).expect("read");
    assert!(copied == piece.repeat(3), "{} bytes", copied.len());
}

#[test]
fn the_destination_is_left_alone_until_the_pipe_has_data() {
    // Verifies: CPY-SRS-014
    let dir = fixture();
    let mut child = copy_pipe(dir.path());
    std::thread::sleep(Duration::from_millis(500));
    let read = || fs::read_to_string(dir.path().join("out")).expect("read");
    assert_eq!(read(), "old", "nobody has opened the pipe for writing yet");

    fs::write(dir.path().join("pipe"), "late").expect("write");
    assert!(child.wait().expect("wait").success());
    assert_eq!(read(), "late");
}

/// The plan compared the content of the pipe with an empty file, and so used up
/// what there was to copy.
#[test]
fn resume_does_not_read_a_pipe_before_the_copy() {
    // Verifies: CPY-SRS-014
    let dir = fixture();
    let out = dir.path().join("out");
    fs::write(&out, "").expect("write");
    let mut child = copy_pipe_with(dir.path(), &["--yes", "--resume"]);
    let pipe = dir.path().join("pipe");
    let writer = std::thread::spawn(move || fs::write(pipe, "data"));

    let mut status = None;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        status = child.try_wait().expect("wait");
        if status.is_some() {
            break;
        }
    }
    if status.is_none() {
        child.kill().expect("kill");
    }
    assert!(status.is_some_and(|status| status.success()), "{status:?}");
    writer.join().expect("join").expect("write");
    assert_eq!(fs::read_to_string(out).expect("read"), "data");
}

#[test]
fn a_copy_that_waits_for_a_pipe_can_be_stopped() {
    // Verifies: CPY-SRS-041
    let dir = fixture();
    let mut child = copy_pipe(dir.path());
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().expect("wait").is_none(), "did not wait");

    kill(
        Pid::from_raw(child.id().try_into().expect("pid")),
        Signal::SIGTERM,
    )
    .expect("kill");
    std::thread::sleep(Duration::from_secs(2));
    let stopped = child.try_wait().expect("wait");
    if stopped.is_none() {
        child.kill().expect("kill");
    }
    assert_eq!(stopped.and_then(|status| status.code()), Some(143));
    assert_eq!(
        fs::read_to_string(dir.path().join("out")).expect("read"),
        "old",
        "the file was touched before there was anything to copy"
    );
}
