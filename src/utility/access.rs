// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who may use a file, and its labels, for a new file that takes its place.
// Implements: CPY-SRS-078, CPY-SRS-079

use std::ffi::OsString;
use std::fs::{File, Metadata, Permissions};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::path::Path;
use xattr::FileExt;

/// The access control list of a file on Linux.
const ACL: &str = "system.posix_acl_access";

/// What the system computes from the content, or removes when a file is written
/// to, as it does with the special mode bits.
const NOT_KEPT: [&str; 4] = [
    "security.capability",
    "security.ima",
    "security.evm",
    "com.apple.provenance",
];

/// Owner, mode, access control list and labels (extended attributes) of a file.
#[derive(Debug)]
pub struct Access {
    metadata: Metadata,
    labels: Vec<(OsString, Vec<u8>)>,
}

/// What could not be kept, and why.
#[derive(Debug)]
pub struct Lost {
    pub what: String,
    pub error: io::Error,
}

impl Lost {
    fn new(what: impl Into<String>) -> impl FnOnce(io::Error) -> Self {
        let what = what.into();
        |error| Self { what, error }
    }

    fn label(name: &OsString) -> impl FnOnce(io::Error) -> Self {
        Self::new(match name.to_str() {
            Some(ACL) => "access control list".to_string(),
            _ => format!("extended attribute `{}`", name.to_string_lossy()),
        })
    }
}

impl Access {
    /// # Errors
    /// A label cannot be read.
    pub fn of(file: &File) -> Result<Self, Lost> {
        let metadata = file.metadata().map_err(Lost::new("mode"))?;
        let names = match file.list_xattr() {
            Ok(names) => names.collect(),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => Vec::new(),
            Err(error) => return Err(Lost::new("extended attributes")(error)),
        };
        let mut labels = Vec::new();
        for name in names {
            if NOT_KEPT.iter().any(|not_kept| name == *not_kept) {
                continue;
            }
            // It can be gone since the list was made.
            if let Some(value) = file.get_xattr(&name).map_err(Lost::label(&name))? {
                labels.push((name, value));
            }
        }
        Ok(Self { metadata, labels })
    }

    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Whether a new file in `directory` has all of this but the mode anyway.
    pub fn is_ordinary(&self, directory: &Metadata) -> bool {
        self.labels.is_empty()
            && self.metadata.uid() == directory.uid()
            && self.metadata.gid() == directory.gid()
    }

    /// Give all of this to the file at `path`, which nobody else can reach yet.
    ///
    /// # Errors
    /// Something cannot be kept. What was given until then stays.
    pub fn give(&self, path: &Path) -> Result<(), Lost> {
        let new = path.symlink_metadata().map_err(Lost::new("mode"))?;
        let (uid, gid) = (self.metadata.uid(), self.metadata.gid());
        // The labels need the right to write, which the mode can take away.
        for (name, value) in self.labels.iter().filter(|(name, _)| name != ACL) {
            let is_there = xattr::get(path, name).is_ok_and(|now| now.as_ref() == Some(value));
            if !is_there {
                xattr::set(path, name, value).map_err(Lost::label(name))?;
            }
        }
        if new.gid() != gid {
            chown(path, None, Some(gid)).map_err(Lost::new("group"))?;
        }
        if new.uid() != uid {
            chown(path, Some(uid), None).map_err(Lost::new("owner"))?;
        }
        // The list comes from the directory, if that has a default one. It goes
        // before the mode is set: with a list, the mode has the mask in the
        // place of the group.
        let list = self.labels.iter().find(|(name, _)| name == ACL);
        if list.is_none() {
            match xattr::get(path, ACL) {
                Ok(Some(_)) => xattr::remove(path, ACL),
                Ok(None) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Unsupported => Ok(()),
                Err(error) => Err(error),
            }
            .map_err(Lost::new("access control list"))?;
        }
        std::fs::set_permissions(path, Permissions::from_mode(self.metadata.mode() & 0o777))
            .map_err(Lost::new("mode"))?;
        if let Some((name, value)) = list {
            xattr::set(path, name, value).map_err(Lost::label(name))?;
        }
        Ok(())
    }
}
