// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which theme and which mode the output for people uses (Standard §11.6 and
//! §18.1). Machine-readable output has neither.
//!
//! A terminal keeps its own background, so ordinary text stays in the
//! terminal's own color and only tags, headings and the progress bar use the
//! theme.

// Implements: CPY-SRS-054, CPY-SRS-055, CPY-SRS-057

mod table;

use serde::Deserialize;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use table::{CVD_NATIVE, THEMES};

const DEFAULT_THEME: &str = "steelbore";
const MONO_THEME: &str = "steelbore-mono";
const HIGH_CONTRAST: &str = "-high-contrast";
const SYSTEM_DECLARATION: &str = "/etc/steelbore/theme.toml";

/// What a color is for. The order is that of the theme table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Accent,
    Structure,
    Success,
    Error,
    Warning,
}

/// The terminal's own colors for each [`Role`], as `steelbore-mono` names them:
/// bright white, blue, green, red and yellow.
const MONO: [u8; 5] = [97, 34, 32, 31, 33];

/// How many colors the terminal can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Depth {
    Basic,
    Indexed,
    True,
}

impl Depth {
    fn detect() -> Self {
        let color_term = env::var("COLORTERM").unwrap_or_default();
        if matches!(color_term.as_str(), "truecolor" | "24bit") {
            Self::True
        } else if env::var("TERM").is_ok_and(|term| term.contains("256color")) {
            Self::Indexed
        } else {
            Self::Basic
        }
    }
}

/// The settings of a configuration file that matter here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preferences {
    pub theme: Option<String>,
    pub accessible: Option<bool>,
}

/// Everything the decision depends on.
#[derive(Debug, Default)]
struct Inputs {
    flag: Preferences,
    config: Preferences,
    user: Declaration,
    system: Declaration,
    theme_variable: Option<String>,
    accessible_variable: Option<bool>,
    /// What suggests accessible mode, if anything does.
    hint: Option<&'static str>,
    no_color: bool,
}

/// `[theme]` of a theme declaration (§11.6.4). A terminal cannot tell whether
/// it is light or dark, so the keys for that are read but not used.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Declaration {
    active: Option<String>,
    #[serde(rename = "dark")]
    _dark: Option<String>,
    #[serde(rename = "light")]
    _light: Option<String>,
    #[serde(rename = "follow-color-scheme")]
    _follow_color_scheme: Option<bool>,
    high_contrast: Option<bool>,
    cvd: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclarationFile {
    #[serde(default)]
    theme: Declaration,
    #[serde(rename = "meta")]
    _meta: Option<toml::Table>,
}

/// The settled look of the output.
#[derive(Debug, Clone)]
pub struct Appearance {
    theme: &'static str,
    /// SGR parameters of each [`Role`].
    codes: [String; 5],
    accessible: bool,
    is_accessible_by_flag: bool,
    description: String,
    warnings: Vec<String>,
}

impl Appearance {
    /// Settle the look from the command line, the configuration, the
    /// environment and the theme declarations of the user and the system.
    pub fn detect(flag: &Preferences, config: &Preferences) -> Self {
        let mut warnings = Vec::new();
        let mut declaration = |path: Option<PathBuf>| {
            path.map(|path| read_declaration(&path, &mut warnings))
                .unwrap_or_default()
        };
        let user = declaration(user_directory().map(|dir| dir.join("steelbore/theme.toml")));
        let system = declaration(Some(PathBuf::from(SYSTEM_DECLARATION)));
        let is_set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
        let inputs = Inputs {
            flag: flag.clone(),
            config: config.clone(),
            user,
            system,
            theme_variable: env::var("SPACECRAFT_THEME")
                .ok()
                .filter(|slug| !slug.is_empty()),
            accessible_variable: env::var("SPACECRAFT_A11Y")
                .ok()
                .and_then(|value| parse_switch(&value)),
            hint: accessibility_hint(),
            no_color: is_set("NO_COLOR"),
        };
        Self::settle(&inputs, Depth::detect(), warnings)
    }

    fn settle(inputs: &Inputs, depth: Depth, mut warnings: Vec<String>) -> Self {
        let (accessible, accessible_source) = accessible_mode(inputs);
        let (base, source) = base_theme(inputs, &mut warnings);
        let (theme, overlay) = variant(base, accessible, inputs);
        let mode = if accessible { "on" } else { "off" };
        let description = format!(
            "theme `{theme}` ({source}{overlay}); accessible mode {mode} ({accessible_source})"
        );
        Self {
            theme,
            codes: codes(theme, depth),
            accessible,
            is_accessible_by_flag: inputs.flag.accessible == Some(true),
            description,
            warnings,
        }
    }

    /// The slug of the theme that is shown.
    pub fn theme(&self) -> &'static str {
        self.theme
    }

    pub fn is_accessible(&self) -> bool {
        self.accessible
    }

    /// Whether accessible mode was asked for on this very command line, which
    /// covers output that goes through a pipe to a speech synthesizer.
    pub fn is_accessible_by_flag(&self) -> bool {
        self.is_accessible_by_flag
    }

    /// The theme, the mode, and what decided them, for `--verbose`.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// What was wrong with a theme name or declaration that was passed over.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// `text` in the color of `role`.
    pub fn paint(&self, role: Role, text: &str) -> String {
        format!("\x1b[{}m{text}\x1b[0m", self.codes[role as usize])
    }
}

/// Read a declaration. One that is missing declares nothing; one that cannot be
/// used is passed over with a warning.
fn read_declaration(path: &Path, warnings: &mut Vec<String>) -> Declaration {
    let reason = match fs::read_to_string(path) {
        Ok(text) => match toml::from_str::<DeclarationFile>(&text) {
            Ok(file) => return file.theme,
            Err(error) => error.message().replace('\n', ", "),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => return Declaration::default(),
        Err(error) => error.to_string(),
    };
    warnings.push(format!("ignoring `{}`: {reason}", path.display()));
    Declaration::default()
}

fn parse_switch(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn accessibility_hint() -> Option<&'static str> {
    if env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        return Some("NO_COLOR");
    }
    if env::var_os("TERM").is_some_and(|term| term == "dumb") {
        return Some("TERM=dumb");
    }
    let modules = env::var("GTK_MODULES").unwrap_or_default();
    let has = |wanted| modules.split(':').any(|module| module == wanted);
    (has("gail") && has("atk")).then_some("GTK_MODULES")
}

fn accessible_mode(inputs: &Inputs) -> (bool, String) {
    let sources = [
        (inputs.flag.accessible, "command line"),
        (inputs.accessible_variable, "SPACECRAFT_A11Y"),
        (inputs.config.accessible, "configuration"),
    ];
    for (choice, source) in sources {
        if let Some(choice) = choice {
            return (choice, source.to_string());
        }
    }
    match inputs.hint {
        Some(hint) => (true, format!("suggested by {hint}")),
        None => (false, "default".to_string()),
    }
}

/// The registered theme called `slug`.
fn registered(slug: &str) -> Option<&'static str> {
    if slug == MONO_THEME {
        return Some(MONO_THEME);
    }
    let theme = THEMES.iter().find(|(name, _)| *name == slug)?;
    Some(theme.0)
}

/// Stage 1 of §11.6.3: the palette, and what decided it. A name that is not
/// registered is passed over.
fn base_theme(inputs: &Inputs, warnings: &mut Vec<String>) -> (&'static str, &'static str) {
    let sources = [
        (&inputs.flag.theme, "command line"),
        (&inputs.config.theme, "configuration"),
        (&inputs.user.active, "user declaration"),
        (&inputs.theme_variable, "SPACECRAFT_THEME"),
        (&inputs.system.active, "system declaration"),
    ];
    for (slug, source) in sources {
        let Some(slug) = slug else { continue };
        match registered(slug) {
            Some(theme) => return (theme, source),
            None => warnings.push(format!("ignoring unknown theme `{slug}` ({source})")),
        }
    }
    (DEFAULT_THEME, "default")
}

/// Stage 2 of §11.6.3: the sibling of `base` that is shown, and why.
fn variant(base: &'static str, accessible: bool, inputs: &Inputs) -> (&'static str, String) {
    let is_cvd_native = CVD_NATIVE.contains(&base);
    let is_pinned = base == MONO_THEME
        || base.ends_with(HIGH_CONTRAST)
        || (base.ends_with("-cvd") && !is_cvd_native);
    if is_pinned {
        return (base, String::new());
    }
    if inputs.no_color {
        return (MONO_THEME, format!(" chose `{base}`, NO_COLOR"));
    }
    let high_contrast = accessible
        || inputs
            .user
            .high_contrast
            .or(inputs.system.high_contrast)
            .unwrap_or(false);
    let contrast = if high_contrast { HIGH_CONTRAST } else { "" };
    let mut note = String::new();
    if inputs.user.cvd.or(inputs.system.cvd).unwrap_or(false) {
        let suffix = if is_cvd_native { "" } else { "-cvd" };
        match registered(&format!("{base}{suffix}{contrast}")) {
            Some(theme) => return (theme, ", color-vision deficiency".to_string()),
            None => note.push_str(", no variant for color-vision deficiency"),
        }
    }
    if high_contrast && let Some(theme) = registered(&format!("{base}{HIGH_CONTRAST}")) {
        note.push_str(", high contrast");
        return (theme, note);
    }
    (base, note)
}

fn codes(theme: &str, depth: Depth) -> [String; 5] {
    let colors = THEMES
        .iter()
        .find(|(name, _)| *name == theme && depth != Depth::Basic)
        .map(|(_, colors)| colors);
    let Some(colors) = colors else {
        return MONO.map(|code| code.to_string());
    };
    colors.map(|color| {
        let [_, red, green, blue] = color.to_be_bytes();
        if depth == Depth::True {
            format!("38;2;{red};{green};{blue}")
        } else {
            format!("38;5;{}", nearest_indexed([red, green, blue]))
        }
    })
}

/// The entry of the 256-color palette that is closest to `color`, among the
/// 6×6×6 cube and the gray ramp. The first 16 entries differ between terminals.
fn nearest_indexed(color: [u8; 3]) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let candidate = |index: u8| match index {
        232.. => [8 + 10 * (index - 232); 3],
        _ => {
            let cube = usize::from(index - 16);
            [LEVELS[cube / 36], LEVELS[cube / 6 % 6], LEVELS[cube % 6]]
        }
    };
    let distance = |index: &u8| -> u32 {
        let other = candidate(*index);
        (0..3)
            .map(|i| u32::from(color[i].abs_diff(other[i])).pow(2))
            .sum()
    };
    (16..=255).min_by_key(distance).unwrap_or(16)
}

/// The directory of the user's theme declaration.
///
/// All programs share that file, so its place is the same on every system.
/// `dirs::config_dir` is another directory on macOS.
fn user_directory() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(dirs::home_dir()?.join(".config")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(inputs: &Inputs) -> Appearance {
        Appearance::settle(inputs, Depth::True, Vec::new())
    }

    fn active(slug: &str) -> Declaration {
        Declaration {
            active: Some(slug.to_string()),
            ..Declaration::default()
        }
    }

    fn theme(slug: &str) -> Preferences {
        Preferences {
            theme: Some(slug.to_string()),
            accessible: None,
        }
    }

    /// The table must say what the canonical theme file says.
    #[test]
    fn the_table_matches_the_theme_file() {
        let file: toml::Table = include_str!("../../assets/steelbore.toml")
            .parse()
            .expect("valid");
        let names = |key: &str| -> Vec<&str> {
            let list = file["meta"][key].as_array().expect("a list");
            list.iter().filter_map(toml::Value::as_str).collect()
        };
        let required = names("registered-set");
        assert_eq!(required.len(), 23);
        for name in [required, names("light-set"), names("cvd-set")].concat() {
            assert!(registered(name).is_some(), "{name}");
        }
        for (name, colors) in THEMES {
            let roles = ["accent", "structure", "success", "error", "warning"];
            for (role, color) in roles.iter().zip(colors) {
                let expected = file["themes"][name][*role].as_str().expect("a color");
                assert!(
                    format!("#{color:06X}").eq_ignore_ascii_case(expected),
                    "{name} {role}"
                );
            }
        }
        for name in names("cvd-native") {
            let base = name.trim_end_matches(HIGH_CONTRAST);
            assert!(CVD_NATIVE.contains(&base), "{name}");
        }
        let mono = &file["themes"][MONO_THEME];
        let words = ["bright-white", "blue", "green", "red", "yellow"];
        for (role, word) in ["accent", "structure", "success", "error", "warning"]
            .iter()
            .zip(words)
        {
            assert_eq!(mono[*role].as_str(), Some(word));
        }
    }

    #[test]
    fn theme_sources_have_the_order_of_the_standard() {
        let mut inputs = Inputs {
            flag: theme("tokyonight"),
            config: theme("steelbore-blue"),
            user: active("steelbore-green"),
            theme_variable: Some("steelbore-magnetar".to_string()),
            system: active("steelbore-biolume"),
            ..Inputs::default()
        };
        assert_eq!(settle(&inputs).theme, "tokyonight");
        inputs.flag.theme = None;
        assert_eq!(settle(&inputs).theme, "steelbore-blue");
        inputs.config.theme = None;
        assert_eq!(settle(&inputs).theme, "steelbore-green");
        inputs.user.active = None;
        assert_eq!(settle(&inputs).theme, "steelbore-magnetar");
        inputs.theme_variable = None;
        assert_eq!(settle(&inputs).theme, "steelbore-biolume");
        inputs.system.active = None;
        assert_eq!(settle(&inputs).theme, "steelbore");
    }

    #[test]
    fn an_unusable_theme_name_is_passed_over_with_a_warning() {
        // Verifies: CPY-SRS-057
        for slug in ["nope", "true", "solarized-dark", "steelbore-classic"] {
            let inputs = Inputs {
                flag: theme(slug),
                system: active("tokyonight"),
                ..Inputs::default()
            };
            let look = settle(&inputs);
            assert_eq!(look.theme, "tokyonight");
            assert_eq!(look.warnings.len(), 1);
            assert!(look.warnings[0].contains(slug));
        }
    }

    #[test]
    fn a_variant_never_changes_the_palette() {
        let shown = |base: &str, accessible, cvd, no_color| {
            let inputs = Inputs {
                flag: Preferences {
                    theme: None,
                    accessible: Some(accessible),
                },
                theme_variable: Some(base.to_string()),
                user: Declaration {
                    cvd: Some(cvd),
                    ..Declaration::default()
                },
                no_color,
                ..Inputs::default()
            };
            settle(&inputs).theme
        };
        let cases = [
            ("tokyonight", false, false, "tokyonight"),
            ("tokyonight", true, false, "tokyonight-high-contrast"),
            ("tokyonight", false, true, "tokyonight-cvd"),
            ("tokyonight", true, true, "tokyonight-cvd-high-contrast"),
            ("steelbore-dawn", false, true, "steelbore-dawn-cvd"),
            ("steelbore-umbra-cvd", false, true, "steelbore-umbra-cvd"),
            (
                "steelbore-umbra-cvd",
                true,
                false,
                "steelbore-umbra-cvd-high-contrast",
            ),
        ];
        for (base, accessible, cvd, expected) in cases {
            assert_eq!(shown(base, accessible, cvd, false), expected);
            assert_eq!(shown(base, accessible, cvd, true), MONO_THEME);
        }
        // A variant that is named outright stays, whatever else is set.
        for pinned in ["tokyonight-cvd", "steelbore-high-contrast", MONO_THEME] {
            assert_eq!(shown(pinned, true, true, true), pinned);
        }
    }

    #[test]
    fn accessible_mode_sources_have_the_order_of_the_standard() {
        let mut inputs = Inputs {
            hint: Some("TERM=dumb"),
            ..Inputs::default()
        };
        assert!(settle(&inputs).is_accessible());
        inputs.config.accessible = Some(false);
        assert!(!settle(&inputs).is_accessible());
        inputs.accessible_variable = Some(true);
        assert!(settle(&inputs).is_accessible());
        inputs.flag.accessible = Some(false);
        assert!(!settle(&inputs).is_accessible());
        assert!(!settle(&Inputs::default()).is_accessible());
    }

    #[test]
    fn a_declared_contrast_is_not_accessible_mode() {
        let mut inputs = Inputs::default();
        inputs.system.high_contrast = Some(true);
        let look = settle(&inputs);
        assert_eq!(look.theme, "steelbore-high-contrast");
        assert!(!look.is_accessible());
    }

    #[test]
    fn colors_fit_the_terminal() {
        let accent = |depth| codes("steelbore", depth)[Role::Accent as usize].clone();
        assert_eq!(accent(Depth::True), "38;2;255;94;0");
        assert_eq!(accent(Depth::Indexed), "38;5;202");
        assert_eq!(accent(Depth::Basic), "97");
        assert_eq!(codes(MONO_THEME, Depth::True)[Role::Error as usize], "31");
        assert_eq!(nearest_indexed([128, 128, 128]), 244);
    }
}
