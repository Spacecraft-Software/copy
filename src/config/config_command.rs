use super::loader::{find_config_files, load_config};
use super::schema::Config;
use crate::appearance::Role;
use crate::cli::introspect::help_footer;
use crate::error::{CliError, CliResult, ConfigError};
use crate::problem::Problem;
use crate::report::{Reporter, Severity, path_values, printable};
use clap::Subcommand;
use serde_json::json;
use std::fs;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Subcommand, Clone)]
pub enum ConfigCommand {
    /// Initialize a new config file with defaults
    #[command(after_help = help_footer("copy config init"))]
    Init {
        #[arg(short, long, help = "Overwrite existing config file")]
        force: bool,
        #[arg(long, help = "show what would be written, and change nothing")]
        dry_run: bool,
    },
    /// Show current config
    #[command(after_help = help_footer("copy config show"))]
    Show,
    /// Show config file locations
    #[command(after_help = help_footer("copy config path"))]
    Path,
}

impl ConfigCommand {
    /// Run the command and print its result.
    ///
    /// # Errors
    /// The problem to report.
    pub fn execute(&self, reporter: &Reporter) -> Result<(), Problem> {
        if !matches!(self, Self::Path) {
            reporter.refuse_print0()?;
        }
        let from_cli = |error| Problem::from_cli(&error, reporter.invocation());
        match self {
            Self::Init { force, dry_run } => {
                // Before the file is written: a usage error changes nothing.
                reporter
                    .check_fields(&["path", "created"])
                    .map_err(from_cli)?;
                let path = init_config(*force, *dry_run).map_err(from_cli)?;
                if reporter.is_machine() {
                    let path = path.to_string_lossy();
                    return reporter.data(json!({ "path": path, "created": !dry_run }));
                }
                let verb = if *dry_run { "Would create" } else { "Created" };
                let path = reporter.painted(Role::Structure, &printable(&path));
                reporter.text(&format!("{verb} config file at: {path}\n"));
            }
            Self::Show => {
                let files = find_config_files();
                let config = load_config().map_err(|error| from_cli(error.into()))?;
                if reporter.is_machine() {
                    return reporter
                        .data(json!({ "files": path_values(&files), "config": config }));
                }
                if files.is_empty() {
                    let hint = Some("copy config init");
                    reporter.message(Severity::Ok, "DEFAULTS", "no config file found", hint);
                }
                let toml = toml_text(&config).map_err(from_cli)?;
                reporter.text(&highlighted(&toml, reporter));
            }
            Self::Path => {
                let path = find_config_files().into_iter().next();
                if reporter.is_machine() {
                    let path = path.as_ref().map(|path| path.to_string_lossy());
                    return reporter.data(json!({ "path": path }));
                }
                match path {
                    Some(path) => reporter.path(&path),
                    None => {
                        let hint = Some("copy config init");
                        reporter.message(Severity::Ok, "DEFAULTS", "no config file found", hint);
                    }
                }
            }
        }
        reporter.flush()
    }
}

/// Write the default configuration for this user. Returns its path.
fn init_config(force: bool, dry_run: bool) -> CliResult<PathBuf> {
    let directory = crate::config::loader::user_directory()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory is known"))?
        .join("copy");
    let path = directory.join("copyconfig.toml");
    let at_path = |error| CliError::File {
        path: path.clone(),
        error,
    };
    if path.symlink_metadata().is_ok() && !force {
        return Err(at_path(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the config file already exists, and `--force` was not given",
        )));
    }
    let content = add_comments_to_config(&toml_text(&Config::default())?);
    if !dry_run {
        fs::create_dir_all(&directory).map_err(at_path)?;
        fs::write(&path, content).map_err(at_path)?;
    }
    Ok(path)
}

fn toml_text(config: &Config) -> CliResult<String> {
    config
        .to_toml_string()
        .map_err(|error| CliError::Config(ConfigError::InvalidValue(error.to_string())))
}

fn highlighted(toml: &str, reporter: &Reporter) -> String {
    let mut text = String::new();
    for line in toml.lines() {
        let line = if line.starts_with('[') {
            reporter.painted(Role::Accent, line)
        } else if let Some((name, value)) = line.split_once('=') {
            format!("{}={value}", reporter.painted(Role::Structure, name))
        } else {
            line.to_string()
        };
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn add_comments_to_config(toml: &str) -> String {
    let header = r#"# copy configuration file
# For more information, see: https://github.com/Spacecraft-Software/copy/blob/spacecraft/docs/configuration.md

"#;

    let mut result = String::from(header);

    for line in toml.lines() {
        // Add section comments
        match line {
            l if l.starts_with("[exclude]") => {
                result.push_str("# Exclude patterns (glob syntax supported)\n");
                result.push_str(
                    "# Example: patterns = [\"*.tmp\", \"*.log\", \"node_modules\", \".git\"]\n",
                );
            }
            l if l.starts_with("[copy]") => {
                result.push_str("\n# Copy operation settings\n");
            }
            l if l.starts_with("[preserve]") => {
                result.push_str("\n# Preserve file attributes\n");
                result.push_str("# mode values: \"none\", \"default\", \"all\", or \"mode,timestamps,ownership\"\n");
            }
            l if l.starts_with("[symlink]") => {
                result.push_str("\n# Symlink handling\n");
                result.push_str("# mode: \"auto\", \"absolute\", \"relative\"\n");
                result
                    .push_str("# follow: \"never\" (-P), \"always\" (-L), \"command-line\" (-H)\n");
            }
            l if l.starts_with("[backup]") => {
                result.push_str("\n# Backup settings\n");
                result.push_str(
                    "# mode: \"none\", \"simple\" (~), \"numbered\" (~1~, ~2~), \"existing\"\n",
                );
            }
            l if l.starts_with("[reflink]") => {
                result.push_str("\n# Copy-on-Write (reflink) settings\n");
                result.push_str("# mode: \"auto\", \"always\", \"never\"\n");
            }
            l if l.starts_with("[progress]") => {
                result.push_str("\n# Progress bar settings\n");
            }
            l if l.starts_with("[progress.bar]") => {
                result.push_str("# Progress bar characters\n");
            }
            l if l.starts_with("[progress.color]") => {
                result.push_str("# Empty: the color of the theme. Or: black, red, green, yellow, blue, magenta, cyan, white\n");
            }
            l if l.starts_with("[theme]") => {
                result.push_str("\n# Color theme, such as \"steelbore\" or \"tokyonight-light\"\n");
                result.push_str("# Empty: the theme that the user or the system declares\n");
            }
            l if l.starts_with("[accessibility]") => {
                result.push_str(
                    "\n# Output for screen readers. Decided by the environment when not set\n",
                );
            }
            _ => {}
        }

        result.push_str(line);
        result.push('\n');
        if line == "[accessibility]" {
            result.push_str("# enabled = true\n");
        }
    }

    result
}
