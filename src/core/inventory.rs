// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a move across file systems has to bring over, and may delete after.
//!
//! The list is made before the copy starts. An item is deleted only if the copy
//! has it and it is still the way it was then, so what changes or appears during
//! the move stays in the source.

// Implements: CPY-SRS-024, CPY-SRS-071, CPY-SRS-072

use crate::error::{CopyError, CopyResult};
use crate::utility::exclude::{ExcludeRules, should_exclude};
use crate::utility::helper::supported;
use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

/// Up to this many items are flushed one by one. Above it, one call flushes the
/// whole file system, which also waits for the data of other programs.
#[cfg(target_os = "linux")]
const FLUSHED_SINGLY: usize = 32;

#[derive(Debug)]
struct Item {
    /// Below the source; empty for the source itself.
    path: PathBuf,
    metadata: Metadata,
}

#[derive(Debug)]
pub struct Inventory<'a> {
    source: &'a Path,
    exclude_rules: Option<&'a ExcludeRules>,
    /// A directory comes before its content.
    items: Vec<Item>,
}

impl<'a> Inventory<'a> {
    /// List `source` and everything below it that is not excluded.
    ///
    /// # Errors
    /// A directory cannot be read, or there is a socket or a device node. The
    /// copy would leave that out, and then it would be lost with the source.
    pub fn take(source: &'a Path, exclude_rules: Option<&'a ExcludeRules>) -> CopyResult<Self> {
        let mut inventory = Self {
            source,
            exclude_rules,
            items: Vec::new(),
        };
        let mut waiting = vec![PathBuf::new()];
        while let Some(path) = waiting.pop() {
            let full = below(source, &path);
            let metadata = full
                .symlink_metadata()
                .map_err(|error| CopyError::path(&full, error))?;
            let kind = metadata.file_type();
            if kind.is_socket() || kind.is_char_device() || kind.is_block_device() {
                let error = io::Error::new(
                    io::ErrorKind::Unsupported,
                    "sockets and device nodes cannot be moved across filesystems",
                );
                return Err(CopyError::path(&full, error));
            }
            if kind.is_dir() {
                for entry in full
                    .read_dir()
                    .map_err(|error| CopyError::path(&full, error))?
                {
                    let entry = entry.map_err(|error| CopyError::path(&full, error))?;
                    if !inventory.is_excluded(&entry.path()) {
                        waiting.push(path.join(entry.file_name()));
                    }
                }
            }
            inventory.items.push(Item { path, metadata });
        }
        Ok(inventory)
    }

    fn is_excluded(&self, path: &Path) -> bool {
        self.exclude_rules
            .is_some_and(|rules| should_exclude(path, self.source, rules))
    }

    /// Fail unless `copied` has every item with the same type, length and link
    /// target, and the source is still the way it was.
    pub fn verify(&self, copied: &Path) -> CopyResult<()> {
        for item in &self.items {
            let from = below(self.source, &item.path);
            let to = below(copied, &item.path);
            let refuse = |reason| CopyError::path(&from, io::Error::other(reason));
            let is_complete = to.symlink_metadata().is_ok_and(|found| {
                found.file_type() == item.metadata.file_type()
                    && (!found.is_file() || found.len() == item.metadata.len())
                    && (!found.is_symlink() || from.read_link().ok() == to.read_link().ok())
            });
            if !is_complete {
                return Err(refuse("the copy is incomplete; source kept"));
            }
            if !from
                .symlink_metadata()
                .is_ok_and(|now| is_unchanged(&item.metadata, &now))
            {
                return Err(refuse("the source changed during the move; source kept"));
            }
        }
        Ok(())
    }

    /// Wait until the storage has the copy, so that a power failure after the
    /// source is deleted cannot lose both.
    pub fn flush(&self, copied: &Path) -> io::Result<()> {
        let flush_singly = || {
            self.items
                .iter()
                .filter(|item| item.metadata.is_file() || item.metadata.is_dir())
                .try_for_each(|item| flush_one(&below(copied, &item.path)))
        };
        #[cfg(target_os = "linux")]
        {
            if self.items.len() <= FLUSHED_SINGLY {
                match flush_singly() {
                    // A file without read permission cannot be opened. Any other
                    // error counts: the system reports it only once.
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
                    result => return result,
                }
            }
            let directory = copied.parent().unwrap_or(copied);
            supported(nix::unistd::syncfs(File::open(directory)?).map_err(io::Error::from))
        }
        #[cfg(not(target_os = "linux"))]
        flush_singly()
    }

    /// Delete the items from the source. Returns what was left there because it
    /// changed or appeared after the list was made; excluded items are not named.
    pub fn delete(&self) -> io::Result<Vec<PathBuf>> {
        let mut changed = Vec::new();
        let mut kept = HashSet::new();
        for item in self.items.iter().rev() {
            let path = below(self.source, &item.path);
            let now = match path.symlink_metadata() {
                Ok(now) => now,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if !is_unchanged(&item.metadata, &now) {
                changed.push(path.clone());
                kept.insert(path);
            } else if !now.is_dir() {
                std::fs::remove_file(&path)?;
            } else if let Err(error) = std::fs::remove_dir(&path) {
                if error.kind() != io::ErrorKind::DirectoryNotEmpty {
                    return Err(error);
                }
                for entry in path.read_dir()? {
                    let child = entry?.path();
                    if !kept.contains(&child) && !self.is_excluded(&child) {
                        changed.push(child);
                    }
                }
                kept.insert(path);
            }
        }
        Ok(changed)
    }
}

/// `base.join("")` would add a slash, which a file does not take.
fn below(base: &Path, path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(path)
    }
}

/// A directory changes whenever an entry is deleted, so only its identity counts.
fn is_unchanged(before: &Metadata, now: &Metadata) -> bool {
    let identity = |found: &Metadata| (found.dev(), found.ino(), found.file_type());
    let state = |found: &Metadata| (found.len(), found.mtime(), found.mtime_nsec());
    identity(before) == identity(now) && (now.is_dir() || state(before) == state(now))
}

/// Wait until the storage has the entry that was renamed from `staging` into
/// `parent`. `staging` can be deleted already.
pub fn flush_rename(parent: &Path, staging: &File) -> io::Result<()> {
    match flush_one(parent) {
        // Entries can be made in a directory that nobody may list.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            #[cfg(target_os = "linux")]
            let result = nix::unistd::syncfs(staging).map_err(io::Error::from);
            #[cfg(not(target_os = "linux"))]
            let result = staging.sync_all();
            supported(result)
        }
        result => result,
    }
}

/// Wait until the storage has this file, or the entries of this directory.
fn flush_one(path: &Path) -> io::Result<()> {
    supported(File::open(path)?.sync_all())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        for side in ["from", "to"] {
            fs::create_dir_all(dir.path().join(side).join("sub")).unwrap();
            fs::write(dir.path().join(side).join("sub/a"), "a").unwrap();
            fs::write(dir.path().join(side).join("b"), "b").unwrap();
        }
        dir
    }

    #[test]
    fn everything_that_was_listed_is_deleted() {
        let dir = tree();
        let from = dir.path().join("from");
        let inventory = Inventory::take(&from, None).unwrap();
        inventory.verify(&dir.path().join("to")).unwrap();
        inventory.flush(&dir.path().join("to")).unwrap();
        assert!(inventory.delete().unwrap().is_empty());
        assert!(!from.exists());
    }

    #[test]
    fn what_changes_or_appears_later_is_kept() {
        // Verifies: CPY-SRS-072
        let dir = tree();
        let from = dir.path().join("from");
        let inventory = Inventory::take(&from, None).unwrap();
        fs::write(from.join("sub/a"), "longer").unwrap();
        fs::write(from.join("sub/new"), "new").unwrap();

        let mut left = inventory.delete().unwrap();
        left.sort();
        assert_eq!(left, [from.join("sub/a"), from.join("sub/new")]);
        assert_eq!(fs::read_to_string(from.join("sub/a")).unwrap(), "longer");
        assert_eq!(fs::read_to_string(from.join("sub/new")).unwrap(), "new");
        assert!(!from.join("b").exists());
    }

    #[test]
    fn a_wrong_copy_or_a_changed_source_is_found() {
        // Verifies: CPY-SRS-072
        let dir = tree();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        let inventory = Inventory::take(&from, None).unwrap();
        inventory.verify(&to).unwrap();

        fs::write(to.join("sub/a"), "longer").unwrap();
        assert!(inventory.verify(&to).is_err());
        fs::remove_file(to.join("sub/a")).unwrap();
        assert!(inventory.verify(&to).is_err());
        fs::write(to.join("sub/a"), "a").unwrap();
        inventory.verify(&to).unwrap();

        // The same length, but written again.
        let later = filetime::FileTime::from_unix_time(1, 0);
        filetime::set_file_mtime(from.join("b"), later).unwrap();
        assert!(inventory.verify(&to).is_err());
    }

    #[test]
    fn a_copy_that_cannot_be_flushed_is_an_error() {
        // Verifies: CPY-SRS-071
        // The order of the calls was seen with `strace`: the copy is flushed,
        // renamed, its directory is flushed, and then the source goes.
        let dir = tree();
        let from = dir.path().join("from");
        let inventory = Inventory::take(&from, None).unwrap();
        assert!(inventory.flush(&dir.path().join("none/none")).is_err());
        assert!(flush_one(&dir.path().join("none")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_large_tree_is_flushed_in_one_call() {
        let dir = tree();
        let from = dir.path().join("from");
        for index in 0..=FLUSHED_SINGLY {
            fs::write(from.join(index.to_string()), "x").unwrap();
        }
        let inventory = Inventory::take(&from, None).unwrap();
        assert!(inventory.items.len() > FLUSHED_SINGLY);
        inventory.flush(&from).unwrap();
    }
}
