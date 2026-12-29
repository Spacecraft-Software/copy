// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command line as it was given, to repeat in messages and hints.

use std::ffi::{OsStr, OsString};

/// Longest command line repeated in output. A shell glob can expand to
/// megabytes, which would drown the message it is part of.
const MAX_COMMAND_CHARS: usize = 2000;

#[derive(Debug, Clone, Default)]
pub struct Invocation {
    /// `copy` or `move`.
    pub tool: &'static str,
    /// Everything after the program name.
    pub args: Vec<OsString>,
}

impl Invocation {
    pub fn from_env(tool: &'static str) -> Self {
        // args_os: paths are not required to be valid UTF-8.
        let args = std::env::args_os().skip(1).collect();
        Self { tool, args }
    }

    /// The arguments with the program name in front, as clap expects them.
    pub fn argv(&self) -> impl Iterator<Item = OsString> + '_ {
        std::iter::once(OsString::from(self.tool)).chain(self.args.iter().cloned())
    }

    /// The command line, quoted for a POSIX shell.
    pub fn command_line(&self) -> String {
        self.with_options("")
    }

    /// The command line with `options` put right after the program name.
    pub fn with_options(&self, options: &str) -> String {
        let mut line = self.tool.to_string();
        if !options.is_empty() {
            line.push(' ');
            line.push_str(options);
        }
        for arg in &self.args {
            line.push(' ');
            line.push_str(&quoted(arg));
            if line.len() > MAX_COMMAND_CHARS {
                line = line.chars().take(MAX_COMMAND_CHARS).collect();
                line.push_str(" ...");
                break;
            }
        }
        line
    }

    /// The command line with `./` in front of the first argument that is `name`,
    /// so that it is taken for a file. A dry run, because a hint must be safe.
    pub fn with_path_prefix(&self, name: &str) -> String {
        let mut changed = self.clone();
        if let Some(arg) = changed.args.iter_mut().find(|arg| *arg == name) {
            *arg = format!("./{name}").into();
        }
        let is_dry_run = self.has("--dry-run");
        changed.with_options(if is_dry_run { "" } else { "--dry-run" })
    }

    /// Whether one of the arguments is exactly `option`.
    pub fn has(&self, option: &str) -> bool {
        self.args.iter().any(|arg| arg == option)
    }
}

/// `word` as one POSIX shell word.
pub fn quoted(word: &OsStr) -> String {
    let word = word.to_string_lossy();
    let is_plain = |c: char| c.is_alphanumeric() || "-_./=:,@%+".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        return word.into_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_quoted_only_when_the_shell_needs_it() {
        assert_eq!(quoted(OsStr::new("dir/naïve-1.txt")), "dir/naïve-1.txt");
        assert_eq!(quoted(OsStr::new("two words")), "'two words'");
        assert_eq!(quoted(OsStr::new("it's $HOME")), r"'it'\''s $HOME'");
        assert_eq!(quoted(OsStr::new("")), "''");
    }

    #[test]
    fn a_huge_command_line_is_cut() {
        let args = vec![OsString::from("x".repeat(100)); 1000];
        let line = Invocation { tool: "copy", args }.command_line();
        assert!(line.len() < MAX_COMMAND_CHARS + 10);
        assert!(line.ends_with(" ..."));
    }
}
