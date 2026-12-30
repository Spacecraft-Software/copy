// Implements: CPY-SRS-061

use crate::appearance::Preferences;
use crate::cli::introspect::{LONG_VERSION, help_footer};
use crate::cli::output::OutputArgs;
use crate::config::config_command::ConfigCommand;
use crate::config::loader::{load_config, load_config_file};
use crate::config::schema::Config;
use crate::error::{CliError, CliResult};
use crate::report::Reporter;
use crate::utility::helper::parse_progress_bar;
use crate::utility::overwrite::Overwrite;
use crate::utility::progress_bar::ProgressOptions;
use crate::utility::{
    exclude::{ExcludePattern, ExcludeRules, build_exclude_rules, parse_exclude_pattern_list},
    helper::{parse_backup_mode, parse_follow_symlink, parse_reflink_mode, parse_symlink_mode},
    preserve::PreserveAttr,
    verify::{Algorithm, Verifier},
};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SymlinkMode {
    Auto,
    Absolute,
    Relative,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq)]
pub enum ReflinkMode {
    Always,
    Auto,
    Clone,
    Copy,
    Never,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq)]
pub enum BackupMode {
    None,
    Numbered,
    Existing,
    Simple,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum FollowSymlink {
    NoDereference,
    Dereference,
    CommandLineSymlink,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Manage configuration
    #[command(after_help = help_footer("copy config"))]
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Print a JSON Schema of the commands, options and output
    #[command(after_help = help_footer("copy schema"))]
    Schema {
        /// Only this command, such as `config init`
        command: Vec<String>,
    },
    /// Print a short summary of what the program can do
    #[command(after_help = help_footer("copy describe"))]
    Describe,
}

#[derive(Parser, Debug)]
#[command(
    name = "copy",
    about = "Copy files and directories, asking before anything is overwritten",
    version = env!("CARGO_PKG_VERSION"),
    long_version = LONG_VERSION,
    after_help = help_footer("copy"),
    disable_help_subcommand = true,
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
pub struct CLIArgs {
    // Input/Output Options
    /// SOURCE... DEST, or just SOURCE... when -t/--target-directory is given
    #[arg(
        value_name = "PATHS",
        help = "Source file(s) or directory(ies) followed by the destination (or only sources with -t)",
        required = true
    )]
    pub paths: Vec<PathBuf>,

    #[arg(
        short = 't',
        long = "target-directory",
        value_name = "DIRECTORY",
        help = "copy all SOURCE arguments into DIRECTORY"
    )]
    pub target_directory: Option<PathBuf>,

    #[arg(
        short = 'e',
        long = "exclude",
        value_name = "PATTERN",
        help = "Exclude files matching pattern (can be specified multiple times, supports comma-separated values)"
    )]
    pub exclude: Vec<String>,

    // Copy Behavior Options
    #[arg(short, short_alias = 'R', long, help = "Copy directories recursively")]
    pub recursive: bool,

    #[arg(
        short = 'j',
        default_value_t = 4,
        help = "Number of parallel copy operations for multiple files"
    )]
    pub parallel: usize,

    #[arg(long = "resume", help = "resume interrupted transfers")]
    pub resume: bool,

    #[arg(
        long = "dry-run",
        help = "show what would be done, including overwrites, and change nothing"
    )]
    pub dry_run: bool,

    #[arg(short = 'a', long, help = "same as -r --no-dereference --preserve=all")]
    pub archive: bool,

    #[arg(
        short = 'n',
        long = "no-clobber",
        help = "do not overwrite an existing file"
    )]
    pub no_clobber: bool,

    #[arg(
        short = 'u',
        long,
        help = "copy only when the SOURCE file is newer than the destination file or when the destination file is missing"
    )]
    pub update: bool,

    #[arg(
        short = 'f',
        long,
        help = "if an existing destination file cannot be opened, remove it and try again"
    )]
    pub force: bool,

    #[arg(
        short = 'i',
        long,
        help = "ask before each overwrite (the default); wins over --yes"
    )]
    pub interactive: bool,

    #[arg(long, help = "overwrite existing files without asking")]
    pub yes: bool,

    #[arg(long, help = "use full source file name under DIRECTORY")]
    pub parents: bool,

    #[arg(
        long = "attributes-only",
        help = "don't copy the file data, just the attributes"
    )]
    pub attributes_only: bool,

    #[arg(
        long = "remove-destination",
        help = "remove each existing destination file before attempting to open it"
    )]
    pub remove_destination: bool,

    // Link and Symlink Options
    #[arg(
        short = 's',
        long = "symbolic-link",
        value_name = "MODE",
        default_missing_value = "auto",
        num_args = 0..=1,
        require_equals = true,
        help = "make symbolic links instead of copying (-s=auto, -s=absolute, or -s=relative)"
    )]
    pub symbolic_link: Option<SymlinkMode>,

    #[arg(
        short = 'l',
        long = "link",
        help = "hard link files instead of copying"
    )]
    pub hard_link: bool,

    #[arg(
        short = 'P',
        long = "no-dereference",
        help = "never follow symbolic links in SOURCE"
    )]
    pub no_dereference: bool,

    #[arg(
        short = 'L',
        long = "dereference",
        help = "always follow symbolic links in SOURCE"
    )]
    pub dereference: bool,

    #[arg(
        short = 'H',
        long = "dereference-command-line",
        help = "follow symbolic links only on command line"
    )]
    pub dereference_command_line: bool,

    // Preservation Options
    #[arg(
        short = 'p',
        long = "preserve",
        value_name = "ATTR_LIST",
        default_missing_value = "",
        num_args = 0..=1,
        require_equals = true,
        help = "preserve the specified attributes (-p alone: mode,ownership,timestamps; --preserve=all, --preserve=mode,xattr,...)"
    )]
    pub preserve: Option<String>,

    // Backup and Reflink Options
    #[arg(
        short = 'b',
        long = "backup",
        value_name = "CONTROL",
        default_missing_value = "existing",
        num_args = 0..=1,
        require_equals = true,
        help = "make a backup of each existing destination file (--backup=none|numbered|existing|simple)"
    )]
    pub backup: Option<BackupMode>,

    #[arg(
        long = "reflink",
        value_name = "WHEN",
        default_missing_value = "auto",
        num_args = 0..=1,
        require_equals = true,
        help = "control clone/CoW copies (--reflink=auto|always|never)"
    )]
    pub reflink: Option<ReflinkMode>,

    #[arg(
        long = "verify",
        visible_alias = "chksum",
        value_name = "ALGORITHM",
        default_missing_value = "xxh3",
        num_args = 0..=1,
        require_equals = true,
        ignore_case = true,
        help = "read each copied file and its source again and compare checksums; all but xxh3 need a program of the system"
    )]
    pub verify: Option<Algorithm>,

    // Config Options (Placed last as meta)
    #[arg(long, value_name = "PATH", help = "Use custom config file")]
    pub config: Option<PathBuf>,

    #[arg(long, help = "Ignore all config files")]
    pub no_config: bool,

    #[command(flatten)]
    pub output: OutputArgs,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Clone)]
pub struct CopyOptions {
    pub recursive: bool,
    pub parallel: usize,
    pub resume: bool,
    /// Where results and messages go.
    pub reporter: Reporter,
    /// What the configuration says about theme and accessible mode.
    pub look: Preferences,
    pub update: bool,
    pub no_clobber: bool,
    pub force: bool,
    /// Whether existing files may be replaced. Only the command line can
    /// allow it; no config key does.
    pub overwrite: Overwrite,
    pub parents: bool,
    pub preserve: PreserveAttr,
    pub attributes_only: bool,
    pub remove_destination: bool,
    pub symbolic_link: Option<SymlinkMode>,
    pub hard_link: bool,
    pub follow_symlink: FollowSymlink,
    pub progress_bar: ProgressOptions,
    pub backup: Option<BackupMode>,
    pub reflink: Option<ReflinkMode>,
    /// Compares each file with its source after the copy.
    pub verify: Option<Verifier>,
    pub exclude_rules: Option<ExcludeRules>,
    pub abort: Arc<AtomicBool>,
}

impl CopyOptions {
    pub fn none() -> Self {
        Self {
            recursive: false,
            parallel: 4,
            resume: false,
            reporter: Reporter::default(),
            look: Preferences::default(),
            update: false,
            no_clobber: false,
            force: false,
            overwrite: Overwrite::default(),
            parents: false,
            preserve: PreserveAttr::none(),
            attributes_only: false,
            remove_destination: false,
            symbolic_link: None,
            hard_link: false,
            follow_symlink: FollowSymlink::NoDereference,
            progress_bar: ProgressOptions::default(),
            backup: None,
            reflink: None,
            verify: None,
            exclude_rules: None,
            abort: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn from_config(config: &Config) -> Self {
        Self {
            recursive: config.copy.recursive,
            parallel: config.copy.parallel,
            resume: config.copy.resume,
            reporter: Reporter::default(),
            look: Preferences::from(config),
            update: false,
            no_clobber: false,
            force: config.copy.force,
            overwrite: Overwrite::default(),
            parents: config.copy.parents,
            preserve: PreserveAttr::from_string(&config.preserve.mode)
                .unwrap_or_else(|_| PreserveAttr::default()),
            attributes_only: config.copy.attributes_only,
            remove_destination: config.copy.remove_destination,
            symbolic_link: parse_symlink_mode(&config.symlink.mode),
            hard_link: false,
            follow_symlink: parse_follow_symlink(&config.symlink.follow),
            progress_bar: parse_progress_bar(config),
            backup: parse_backup_mode(&config.backup.mode),
            reflink: parse_reflink_mode(&config.reflink.mode),
            verify: None,
            exclude_rules: None,
            abort: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl CLIArgs {
    pub fn validate(self) -> CliResult<(Vec<PathBuf>, PathBuf, CopyOptions)> {
        let config = load_config_if_needed(&self).map_err(CliError::Config)?;

        // Start with config or defaults
        let mut options = if let Some(ref cfg) = config {
            CopyOptions::from_config(cfg)
        } else {
            CopyOptions::none()
        };

        // CLI args override config
        apply_cli_overrides(&mut options, &self).map_err(CliError::Validation)?;

        // Build exclude rules
        let all_patterns =
            build_all_exclude_patterns(&self, config.as_ref()).map_err(CliError::Exclude)?;
        options.exclude_rules = build_exclude_rules(all_patterns).map_err(CliError::Exclude)?;

        // Validate conflicts
        validate_conflicts(&options, self.verify.is_some()).map_err(CliError::Validation)?;

        options.verify = self
            .verify
            .map(Verifier::new)
            .transpose()
            .map_err(CliError::Validation)?;

        // Handle attributes_only special case
        if options.attributes_only {
            options.preserve = PreserveAttr::all();
        }

        let mut sources = self.paths;
        let destination = match self.target_directory {
            Some(target) => target,
            None => match sources.pop() {
                Some(last) if !sources.is_empty() => last,
                _ => {
                    return Err(CliError::MissingArgument(
                        "missing destination operand (or use -t/--target-directory)".to_string(),
                    ));
                }
            },
        };

        Ok((sources, destination, options))
    }
}

fn load_config_if_needed(copy_args: &CLIArgs) -> crate::error::ConfigResult<Option<Config>> {
    if copy_args.no_config {
        return Ok(None);
    }

    if let Some(custom_path) = &copy_args.config {
        return Ok(Some(load_config_file(custom_path)?));
    }

    Ok(Some(load_config()?))
}

fn apply_cli_overrides(options: &mut CopyOptions, copy_args: &CLIArgs) -> Result<(), String> {
    // Boolean flags - when present, they override
    if copy_args.recursive {
        options.recursive = true;
    }
    if copy_args.force {
        options.force = true;
    }
    options.overwrite = Overwrite::from_flags(copy_args.yes, copy_args.interactive);
    if copy_args.resume {
        options.resume = true;
    }
    if copy_args.update {
        options.update = true;
    }
    if copy_args.no_clobber {
        options.no_clobber = true;
    }
    if copy_args.archive {
        options.recursive = true;
        options.preserve = PreserveAttr::all();
    }
    if copy_args.parents {
        options.parents = true;
    }
    if copy_args.attributes_only {
        options.attributes_only = true;
    }
    if copy_args.remove_destination {
        options.remove_destination = true;
    }
    if copy_args.hard_link {
        options.hard_link = true;
    }

    // Optional fields - when Some, they override
    if copy_args.symbolic_link.is_some() {
        options.symbolic_link = copy_args.symbolic_link;
    }
    if copy_args.backup.is_some() {
        options.backup = copy_args.backup;
    }
    if copy_args.reflink.is_some() {
        options.reflink = copy_args.reflink;
    }
    if let Some(preserve_str) = &copy_args.preserve {
        options.preserve = PreserveAttr::from_string(preserve_str)
            .map_err(|e| format!("unable to parse preserve attribute: {}", e))?;
    }

    options.parallel = copy_args.parallel;

    options.follow_symlink = copy_args.follow_symlink_mode()?;
    let explicit_deref =
        copy_args.no_dereference || copy_args.dereference || copy_args.dereference_command_line;
    if copy_args.archive && !copy_args.dereference && !copy_args.dereference_command_line {
        options.follow_symlink = FollowSymlink::NoDereference;
    } else if copy_args.hard_link && !explicit_deref {
        // GNU cp: -l without -P/-H/-L links the symlink targets (DEREF_ALWAYS).
        options.follow_symlink = FollowSymlink::Dereference;
    }

    Ok(())
}

fn build_all_exclude_patterns(
    copy_args: &CLIArgs,
    config: Option<&Config>,
) -> crate::error::ExcludeResult<Vec<ExcludePattern>> {
    let mut all_patterns = Vec::new();

    if let Some(cfg) = config {
        for pattern_str in &cfg.exclude.patterns {
            all_patterns.extend(parse_exclude_pattern_list(pattern_str)?);
        }
    }

    all_patterns.extend(copy_args.parse_exclude_patterns()?);
    Ok(all_patterns)
}

fn validate_conflicts(options: &CopyOptions, verifies: bool) -> Result<(), String> {
    if verifies {
        let other = match options {
            _ if options.symbolic_link.is_some() => Some("--symbolic-link"),
            _ if options.hard_link => Some("--link"),
            _ if options.attributes_only => Some("--attributes-only"),
            _ => None,
        };
        if let Some(other) = other {
            return Err(format!(
                "--verify and {other} cannot be used together: no data is copied"
            ));
        }
    }

    if options.no_clobber && options.backup.is_some_and(|b| b != BackupMode::None) {
        return Err("--backup and --no-clobber cannot be used together".to_string());
    }

    if options.reflink.is_some() {
        if options.hard_link {
            return Err("--reflink and --link cannot be used together".to_string());
        }
        if options.symbolic_link.is_some() {
            return Err("--reflink and --symbolic-link cannot be used together".to_string());
        }
    }

    if options.symbolic_link.is_some() {
        if options.hard_link {
            return Err("--symbolic-link and --link cannot be used together".to_string());
        }
        if options.resume {
            return Err("--symbolic-link and --resume cannot be used together".to_string());
        }
        if options.attributes_only {
            return Err(
                "--symbolic-link and --attributes-only cannot be used together".to_string(),
            );
        }
    }

    if options.hard_link {
        if options.resume {
            return Err("--link and --resume cannot be used together".to_string());
        }
        if options.attributes_only {
            return Err("--link and --attributes-only cannot be used together".to_string());
        }
    }

    Ok(())
}

impl CLIArgs {
    pub fn follow_symlink_mode(&self) -> Result<FollowSymlink, String> {
        match (
            self.no_dereference,
            self.dereference,
            self.dereference_command_line,
        ) {
            (true, false, false) => Ok(FollowSymlink::NoDereference),
            (false, true, false) => Ok(FollowSymlink::Dereference),
            (false, false, true) => Ok(FollowSymlink::CommandLineSymlink),
            (false, false, false) => Ok(FollowSymlink::NoDereference),
            _ => Err("only one of -P, -L, or -H may be specified".to_string()),
        }
    }

    pub fn parse_exclude_patterns(&self) -> crate::error::ExcludeResult<Vec<ExcludePattern>> {
        let mut patterns = Vec::new();

        for pattern_str in &self.exclude {
            patterns.extend(parse_exclude_pattern_list(pattern_str)?);
        }

        Ok(patterns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_symlink_and_hardlink_conflict() {
        let args = CLIArgs {
            paths: vec![PathBuf::from("source.txt"), PathBuf::from("dest.txt")],
            target_directory: None,
            recursive: false,
            parallel: 4,
            resume: false,
            dry_run: false,
            output: OutputArgs::default(),
            archive: false,
            no_clobber: false,
            update: false,
            force: false,
            interactive: false,
            yes: false,
            parents: false,
            preserve: None,
            attributes_only: false,
            remove_destination: false,
            symbolic_link: Some(SymlinkMode::Auto),
            hard_link: true,
            dereference: true,
            no_dereference: false,
            dereference_command_line: false,
            backup: None,
            reflink: None,
            verify: None,
            exclude: Vec::new(),
            no_config: false,
            config: None,
            command: None,
        };

        let result = args.validate();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("symbolic-link"));
    }

    #[test]
    fn test_validate_symlink_and_resume_conflict() {
        let args = CLIArgs {
            paths: vec![PathBuf::from("source.txt"), PathBuf::from("dest.txt")],
            target_directory: None,
            recursive: false,
            parallel: 4,
            resume: true,
            dry_run: false,
            output: OutputArgs::default(),
            archive: false,
            no_clobber: false,
            update: false,
            force: false,
            interactive: false,
            yes: false,
            parents: false,
            preserve: None,
            attributes_only: false,
            remove_destination: false,
            symbolic_link: Some(SymlinkMode::Auto),
            hard_link: false,
            dereference: true,
            no_dereference: false,
            dereference_command_line: false,
            backup: None,
            reflink: None,
            verify: None,
            exclude: Vec::new(),
            no_config: false,
            config: None,
            command: None,
        };

        let result = args.validate();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("--resume"));
    }

    #[test]
    fn test_validate_hardlink_and_resume_conflict() {
        let args = CLIArgs {
            paths: vec![PathBuf::from("source.txt"), PathBuf::from("dest.txt")],
            target_directory: None,
            recursive: false,
            parallel: 4,
            resume: true,
            dry_run: false,
            output: OutputArgs::default(),
            archive: false,
            no_clobber: false,
            update: false,
            force: false,
            interactive: false,
            yes: false,
            parents: false,
            preserve: None,
            attributes_only: false,
            remove_destination: false,
            symbolic_link: None,
            hard_link: true,
            dereference: true,
            no_dereference: false,
            dereference_command_line: false,
            backup: None,
            reflink: None,
            verify: None,
            exclude: Vec::new(),
            no_config: false,
            config: None,
            command: None,
        };

        let result = args.validate();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("link"));
    }

    #[test]
    fn test_validate_success() {
        let args = CLIArgs {
            paths: vec![PathBuf::from("source.txt"), PathBuf::from("dest.txt")],
            target_directory: None,
            recursive: false,
            parallel: 4,
            resume: false,
            dry_run: false,
            output: OutputArgs::default(),
            archive: false,
            no_clobber: false,
            update: false,
            force: false,
            interactive: false,
            yes: false,
            parents: false,
            preserve: None,
            attributes_only: false,
            remove_destination: false,
            symbolic_link: None,
            hard_link: false,
            dereference: true,
            no_dereference: false,
            dereference_command_line: false,
            backup: None,
            reflink: None,
            verify: None,
            exclude: Vec::new(),
            no_config: false,
            config: None,
            command: None,
        };

        let result = args.validate();
        assert!(result.is_ok());
    }
}
