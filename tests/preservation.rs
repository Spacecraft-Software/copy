//! What belongs to a file besides its data, and has to survive a copy.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use tempfile::TempDir;

fn copy(dir: &Path, args: &[&str]) {
    cargo_bin_cmd!("copy")
        .args(args)
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(dir)
        .assert()
        .success();
}

#[test]
fn hard_links_stay_together() {
    // Verifies: CPY-SRS-018
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::create_dir(path.join("s")).expect("mkdir");
    fs::write(path.join("s/a"), "data").expect("write");
    fs::hard_link(path.join("s/a"), path.join("s/b")).expect("link");
    fs::write(path.join("s/c"), "data").expect("write");

    copy(path, &["-r", "-p=links", "s", "d"]);
    let inode = |name: &str| fs::metadata(path.join("d/s").join(name)).expect(name).ino();
    assert_eq!(inode("a"), inode("b"));
    assert_ne!(inode("a"), inode("c"));
    assert_ne!(inode("a"), fs::metadata(path.join("s/a")).expect("a").ino());
}

#[test]
fn extended_attributes_are_kept() {
    // Verifies: CPY-SRS-019
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    fs::write(path.join("a"), "data").expect("write");
    match xattr::set(path.join("a"), "user.origin", b"here") {
        // The sandbox of a Nix build does not allow them.
        Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {
            eprintln!("not checked: there are no extended attributes here");
            return;
        }
        result => result.expect("set"),
    }

    copy(path, &["-p=xattr", "a", "b"]);
    let kept = xattr::get(path.join("b"), "user.origin").expect("get");
    assert_eq!(kept.as_deref(), Some(&b"here"[..]));
}

#[test]
fn holes_stay_holes() {
    // Verifies: CPY-SRS-020
    const SIZE: u64 = 64 << 20;
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path();
    let mut file = File::create(path.join("a")).expect("create");
    file.set_len(SIZE).expect("set_len");
    file.seek(SeekFrom::Start(SIZE / 2)).expect("seek");
    file.write_all(b"in the middle").expect("write");
    file.sync_all().expect("sync");

    // A clone would keep the holes without any work of ours.
    copy(path, &["--reflink=never", "a", "b"]);
    let copied = fs::metadata(path.join("b")).expect("metadata");
    assert_eq!(copied.len(), SIZE);
    assert!(
        copied.blocks() * 512 < SIZE / 4,
        "{} blocks",
        copied.blocks()
    );
    assert!(fs::read(path.join("a")).expect("a") == fs::read(path.join("b")).expect("b"));
}
