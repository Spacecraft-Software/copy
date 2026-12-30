// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! A checked copy is a new file. Who may use the old one must not change.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const ACL: &str = "system.posix_acl_access";

/// An access control list: the owner, one more user, the group, the mask and
/// the others.
fn acl(owner: u16, user: u16, group: u16, mask: u16, other: u16) -> Vec<u8> {
    let mut bytes = 2u32.to_le_bytes().to_vec();
    let nobody = u32::MAX;
    for (tag, permissions, id) in [
        (0x01u16, owner, nobody),
        (0x02, user, 1),
        (0x04, group, nobody),
        (0x10, mask, nobody),
        (0x20, other, nobody),
    ] {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(permissions.to_le_bytes());
        bytes.extend(id.to_le_bytes());
    }
    bytes
}

fn copy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_copy"))
        .arg("--yes")
        .args(args)
        .env("HOME", "/nonexistent")
        .env("XDG_CONFIG_HOME", "/nonexistent")
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("copy runs")
}

fn message(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A new file `a` and an old file `b`.
fn fixture() -> TempDir {
    let dir = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).expect("temp dir");
    for (name, text, mode) in [("a", "new", 0o644), ("b", "old", 0o600)] {
        let path = dir.path().join(name);
        fs::write(&path, text).expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
    }
    dir
}

/// Mode, access control list and label of a file.
fn access(path: &Path) -> (u32, Option<Vec<u8>>, Option<Vec<u8>>) {
    (
        fs::metadata(path).expect("metadata").mode() & 0o7777,
        xattr::get(path, ACL).expect("acl"),
        xattr::get(path, "user.label").expect("label"),
    )
}

#[test]
fn a_checked_copy_keeps_the_access_rules_and_labels() {
    // Verifies: CPY-SRS-078
    // The mode of a file with a list shows the mask as that of the group, so
    // that a file with this mode and no list was open to the group.
    let lists = [None, Some(acl(6, 6, 0, 6, 0)), Some(acl(7, 4, 4, 5, 1))];
    for list in &lists {
        for options in [
            &["--no-config"][..],
            &["-p=timestamps"],
            &["-p=mode"],
            &["-p=xattr"],
            &["-p=all"],
            &[],
        ] {
            for from in [None, Some(acl(6, 4, 0, 4, 0))] {
                let results = [&[][..], &["--verify"]].map(|check| {
                    let dir = fixture();
                    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
                    if let Some(list) = list
                        && xattr::set(&b, ACL, list).is_err()
                    {
                        return None; // No such lists on this file system.
                    }
                    if let Some(from) = &from {
                        xattr::set(&a, ACL, from).ok()?;
                    }
                    xattr::set(&b, "user.label", b"kept").ok()?;
                    let output = copy(dir.path(), &[options, check, &["a", "b"]].concat());
                    assert!(output.status.success(), "{}", message(&output));
                    assert_eq!(fs::read_to_string(&b).expect("read"), "new");
                    Some(access(&b))
                });
                assert_eq!(results[0], results[1], "{list:?} {options:?} {from:?}");
            }
        }
    }
}

#[test]
fn a_checked_copy_does_not_take_the_rules_of_its_directory() {
    // Verifies: CPY-SRS-078
    let dir = fixture();
    let inherited = "system.posix_acl_default";
    if xattr::set(dir.path(), inherited, &acl(7, 7, 7, 7, 7)).is_err() {
        return;
    }
    let before = access(&dir.path().join("b"));
    let output = copy(dir.path(), &["-p=timestamps", "--verify", "a", "b"]);
    assert!(output.status.success(), "{}", message(&output));
    assert_eq!(access(&dir.path().join("b")), before);
}

#[test]
fn a_label_that_cannot_be_kept_stops_the_copy() {
    // Verifies: CPY-SRS-079
    // A file may be written to without the right to read it, and then nobody
    // can read its labels either.
    let dir = fixture();
    let b = dir.path().join("b");
    if xattr::set(&b, "user.label", b"kept").is_err() {
        return;
    }
    fs::set_permissions(&b, fs::Permissions::from_mode(0o200)).expect("chmod");
    if fs::read(&b).is_ok() {
        return; // The superuser can read everything.
    }
    let output = copy(dir.path(), &["--verify", "a", "b"]);
    assert_eq!(output.status.code(), Some(4), "{}", message(&output));
    assert!(message(&output).contains("--remove-destination"));
    fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).expect("chmod");
    assert_eq!(fs::read_to_string(&b).expect("read"), "old");
    assert_eq!(fs::read_dir(dir.path()).expect("read").count(), 2);

    let output = copy(dir.path(), &["--verify", "--remove-destination", "a", "b"]);
    assert!(output.status.success(), "{}", message(&output));
    assert_eq!(access(&b).2, None);
}

#[test]
fn other_hard_links_that_keep_the_old_content_are_named() {
    // Verifies: CPY-SRS-080
    let dir = fixture();
    fs::hard_link(dir.path().join("b"), dir.path().join("c")).expect("link");
    let output = copy(dir.path(), &["a", "b"]);
    assert!(!message(&output).contains("hard link"));
    let output = copy(dir.path(), &["--verify", "a", "b"]);
    assert!(output.status.success());
    let text = message(&output);
    assert!(text.contains("`b`") && text.contains("hard link"), "{text}");
    let output = copy(dir.path(), &["--verify", "a", "b"]);
    assert!(!message(&output).contains("hard link"));

    // With `-a`, the other name is linked again, and nothing is left behind.
    // Without it, both names are replaced, one after the other.
    let dir = fixture();
    let path = dir.path();
    for name in ["s", "d", "d/s"] {
        fs::create_dir(path.join(name)).expect("mkdir");
    }
    fs::write(path.join("s/x"), "1").expect("write");
    fs::hard_link(path.join("s/x"), path.join("s/y")).expect("link");
    for option in ["-a", "-r"] {
        for has_third_name in [false, true] {
            for name in ["d/s/x", "d/s/y", "third"] {
                let _ = fs::remove_file(path.join(name));
            }
            fs::write(path.join("d/s/x"), "old").expect("write");
            fs::hard_link(path.join("d/s/x"), path.join("d/s/y")).expect("link");
            if has_third_name {
                fs::hard_link(path.join("d/s/x"), path.join("third")).expect("link");
            }
            let output = copy(path, &[option, "--verify", "s", "d"]);
            let text = message(&output);
            assert!(output.status.success(), "{text}");
            for name in ["d/s/x", "d/s/y"] {
                assert_eq!(fs::read_to_string(path.join(name)).expect("read"), "1");
            }
            assert_eq!(
                text.contains("hard link"),
                has_third_name,
                "{option} {text}"
            );
        }
    }
}

#[test]
fn access_rules_and_labels_are_copied_through_links() {
    // Verifies: CPY-SRS-016, CPY-SRS-017
    let list = acl(6, 4, 0, 4, 0);
    for option in ["-p=mode", "-p=xattr", "-p=all"] {
        // `link-a` stands for the source, and `link-b` for the destination.
        for (from, to) in [("a", "link-b"), ("link-a", "b"), ("link-a", "link-b")] {
            let dir = fixture();
            let path = dir.path();
            for name in ["a", "b"] {
                std::os::unix::fs::symlink(name, path.join(format!("link-{name}"))).expect("link");
            }
            if xattr::set(path.join("a"), ACL, &list).is_err()
                || xattr::set(path.join("a"), "user.label", b"new").is_err()
            {
                return;
            }
            let output = copy(path, &["-L", option, from, to]);
            assert!(
                output.status.success(),
                "{option} {from} {to}: {}",
                message(&output)
            );
            let (_, rules, label) = access(&path.join("b"));
            assert_eq!(rules.as_deref(), Some(&list[..]), "{option} {from} {to}");
            assert_eq!(label.is_some(), option != "-p=mode", "{option} {from} {to}");
            let link = fs::symlink_metadata(path.join("link-b")).expect("metadata");
            assert!(link.is_symlink());
        }
    }
}
