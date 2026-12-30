// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything that reads text from outside: the command line, exclude patterns,
//! attribute lists, configuration files, and file names that are printed. None
//! may panic, and printed names may hold no control character.

// Verifies: CPY-SRS-048, CPY-SRS-061

#![no_main]

use clap::Parser;
use copy::cli::args::CLIArgs;
use copy::cli::invocation::quoted;
use copy::cli::move_args::MoveArgs;
use copy::config::schema::{Config, PartialConfig};
use copy::report::{escaped, printable};
use copy::utility::exclude::{build_exclude_rules, parse_exclude_pattern_list, should_exclude};
use copy::utility::preserve::PreserveAttr;
use libfuzzer_sys::fuzz_target;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

fuzz_target!(|data: &[u8]| {
    let Some((&choice, data)) = data.split_first() else {
        return;
    };
    let name = OsStr::from_bytes(data);
    match choice % 5 {
        0 => {
            assert!(!printable(Path::new(name)).chars().any(char::is_control));
            quoted(name);
        }
        1 => {
            let words = data.split(|byte| *byte == 0).map(OsStr::from_bytes);
            let _ = CLIArgs::try_parse_from(std::iter::once(OsStr::new("copy")).chain(words));
            let words = data.split(|byte| *byte == 0).map(OsStr::from_bytes);
            let _ = MoveArgs::try_parse_from(std::iter::once(OsStr::new("move")).chain(words));
        }
        _ => {
            let Ok(text) = std::str::from_utf8(data) else {
                return;
            };
            match choice % 5 {
                2 => {
                    // The first line is the pattern list, the rest is a path.
                    let (patterns, path) = text.split_once('\n').unwrap_or((text, "a/b"));
                    if let Ok(patterns) = parse_exclude_pattern_list(patterns)
                        && let Ok(Some(rules)) = build_exclude_rules(patterns)
                    {
                        should_exclude(&Path::new("src").join(path), Path::new("src"), &rules);
                    }
                }
                3 => {
                    if let Ok(partial) = toml::from_str::<PartialConfig>(text) {
                        let mut config = Config::default();
                        config.merge_partial(partial);
                        // What was understood can be written and read again.
                        let written = config.to_toml_string().expect("writable");
                        toml::from_str::<PartialConfig>(&written).expect("readable");
                    }
                }
                _ => {
                    let _ = PreserveAttr::from_string(text);
                    assert!(!escaped(text).chars().any(char::is_control));
                }
            }
        }
    }
});
