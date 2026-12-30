// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `--verify`, and what `move` removes from another file system.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const ALGORITHMS: [&str; 14] = [
    "xxh3", "md5", "sha1", "sha224", "sha256", "sha384", "sha512", "sha3-256", "sha3-512",
    "blake2b", "blake3", "sm3", "xxh64", "xxh128",
];

fn run_with(program: &str, dir: &Path, path: Option<&Path>, args: &[&str]) -> Output {
    let program = match program {
        "copy" => env!("CARGO_BIN_EXE_copy"),
        _ => env!("CARGO_BIN_EXE_move"),
    };
    let mut command = Command::new(program);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    command
        .args(args)
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("the program runs")
}

fn message(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| format!("<{error}>"))
}

/// A folder with only this `md5sum`, a shell script.
fn fake_md5sum(dir: &Path, script: &str) -> PathBuf {
    let shell = std::env::var("PATH")
        .expect("PATH")
        .split(':')
        .map(|dir| Path::new(dir).join("sh"))
        .find(|shell| shell.exists())
        .expect("a shell");
    let programs = dir.join("programs");
    fs::create_dir(&programs).expect("mkdir");
    let program = programs.join("md5sum");
    fs::write(&program, format!("#!{}\n{script}", shell.display())).expect("write");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("chmod");
    programs
}

/// Right for no data, and different at every call for other data.
const UNRELIABLE: &str = r#"
if read -r line || [ -n "$line" ]; then
    printf '%032d  -\n' "$$"
else
    echo 'd41d8cd98f00b204e9800998ecf8427e  -'
fi
"#;

/// Two folders on different file systems, if this machine has them.
fn apart() -> Option<(TempDir, TempDir)> {
    let here = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("temp dir");
    let device = |path: &Path| fs::metadata(path).expect("metadata").dev();
    ["/dev/shm".into(), std::env::temp_dir(), "/var/tmp".into()]
        .iter()
        .filter_map(|path| TempDir::new_in(path).ok())
        .find(|there| device(there.path()) != device(here.path()))
        .map(|there| (here, there))
}

#[test]
fn every_algorithm_verifies_or_is_refused_before_the_copy() {
    // Verifies: CPY-SRS-073, CPY-SRS-074
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("tree")).expect("mkdir");
    fs::write(path.join("tree/empty"), "").expect("write");
    fs::write(path.join("tree/-n \\ name\n"), "small").expect("write");
    fs::write(path.join("tree/large"), "0123456789".repeat(200_000)).expect("write");

    let mut usable = 0;
    for algorithm in ALGORITHMS {
        let out = path.join(algorithm);
        let option = format!("--verify={algorithm}");
        let output = run_with("copy", path, None, &["-r", &option, "tree", algorithm]);
        if output.status.success() {
            usable += 1;
            assert!(message(&output).contains("verified 3 files"), "{output:?}");
            assert_eq!(read(out.join("tree/large")).len(), 2_000_000);
        } else {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(!out.exists(), "{algorithm}");
        }
    }
    assert!(usable >= 1, "one algorithm is built in");
}

#[test]
fn the_built_in_algorithm_needs_no_program_and_the_others_do() {
    // Verifies: CPY-SRS-074
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "A").expect("write");
    let none = path.join("no-programs");

    let output = run_with("copy", path, Some(&none), &["--verify", "a", "b"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(path.join("b")), "A");

    for program in ["copy", "move"] {
        let args = ["--yes", "--verify=SHA-256", "a", "c"];
        let output = run_with(program, path, Some(&none), &args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(message(&output).contains("sha256sum"), "{output:?}");
        assert!(message(&output).contains("this system has xxh3"));
        assert!(!path.join("c").exists() && path.join("a").exists());
    }
}

#[test]
fn a_program_that_computes_something_else_is_refused() {
    // Verifies: CPY-SRS-074
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "A").expect("write");
    let programs = fake_md5sum(path, "echo '00000000000000000000000000000000  -'\n");
    let output = run_with("copy", path, Some(&programs), &["--verify=md5", "a", "b"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!path.join("b").exists());
}

#[test]
fn a_different_checksum_is_an_error() {
    // Verifies: CPY-SRS-073
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "A").expect("write");
    let programs = fake_md5sum(path, UNRELIABLE);
    let output = run_with("copy", path, Some(&programs), &["--verify=md5", "a", "b"]);
    assert!(!output.status.success(), "{output:?}");
    assert!(message(&output).contains("differs from the source"));
    assert!(!message(&output).contains("verified 1"));
}

#[test]
fn a_move_with_a_different_checksum_keeps_the_source() {
    // Verifies: CPY-SRS-075
    let Some((here, there)) = apart() else { return };
    let tools = TempDir::new().expect("temp dir");
    let programs = fake_md5sum(tools.path(), UNRELIABLE);
    let source = here.path().join("a");
    fs::write(&source, "A").expect("write");
    let target = there.path().join("a");
    let target = target.to_str().expect("UTF-8");

    let args = ["--verify=md5", "a", target];
    let output = run_with("move", here.path(), Some(&programs), &args);
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(read(&source), "A");
    assert_eq!(fs::read_dir(there.path()).expect("read").count(), 0);

    let output = run_with("move", here.path(), None, &["--verify", "a", target]);
    assert!(output.status.success(), "{output:?}");
    assert!(!source.exists());
    assert_eq!(read(target), "A");
}

#[test]
fn a_move_leaves_only_excluded_items_behind() {
    // Verifies: CPY-SRS-072
    let Some((here, there)) = apart() else { return };
    let tree = here.path().join("tree");
    fs::create_dir_all(tree.join("sub/deep")).expect("mkdir");
    fs::create_dir(tree.join("all")).expect("mkdir");
    fs::write(tree.join("sub/deep/a"), "A").expect("write");
    fs::write(tree.join("sub/deep/a.log"), "L").expect("write");
    fs::write(tree.join("all/b"), "B").expect("write");
    let _socket = std::os::unix::net::UnixListener::bind(tree.join("s.log")).expect("bind");
    let target = there.path().join("tree");

    let args = ["-e", "*.log", "tree", target.to_str().expect("UTF-8")];
    let output = run_with("move", here.path(), None, &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(read(target.join("sub/deep/a")), "A");
    assert_eq!(read(target.join("all/b")), "B");
    assert_eq!(read(tree.join("sub/deep/a.log")), "L");
    assert!(tree.join("s.log").exists());
    assert!(!tree.join("sub/deep/a").exists() && !tree.join("all").exists());
}

#[test]
fn what_cannot_be_read_again_is_refused() {
    // Verifies: CPY-SRS-073
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "A").expect("write");
    let args = ["--yes", "--verify", "a", "/dev/null"];
    assert!(!run_with("copy", path, None, &args).status.success());
    let args = ["--verify", "/dev/null", "b"];
    assert!(!run_with("copy", path, None, &args).status.success());
    assert!(!path.join("b").exists());

    for option in ["-s", "-l", "--attributes-only"] {
        let output = run_with("copy", path, None, &["--verify", option, "a", "c"]);
        assert_eq!(output.status.code(), Some(2), "{option}: {output:?}");
    }
}

#[test]
fn an_unreadable_mode_does_not_stop_the_check() {
    // Verifies: CPY-SRS-073
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "A").expect("write");
    fs::set_permissions(path.join("a"), fs::Permissions::from_mode(0o400)).expect("chmod");
    let output = run_with("copy", path, None, &["-p=all", "--verify", "a", "b"]);
    assert!(output.status.success(), "{output:?}");
    let mode = fs::metadata(path.join("b")).expect("metadata").mode();
    assert_eq!(mode & 0o777, 0o400);
}

#[test]
fn a_move_works_into_a_folder_that_cannot_be_listed() {
    // Verifies: CPY-SRS-071
    let Some((here, there)) = apart() else { return };
    fs::write(here.path().join("a"), "A").expect("write");
    let parent = there.path().join("drop");
    fs::create_dir(&parent).expect("mkdir");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o333)).expect("chmod");
    let target = parent.join("a");

    let args = ["a", target.to_str().expect("UTF-8")];
    let output = run_with("move", here.path(), None, &args);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).expect("chmod");
    assert!(output.status.success(), "{output:?}");
    assert!(!here.path().join("a").exists());
    assert_eq!(read(&target), "A");
    assert_eq!(fs::read_dir(&parent).expect("read").count(), 1);
}
