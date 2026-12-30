use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::utility::access::Lost;

#[derive(Debug)]
pub enum CliError {
    Io(io::Error),
    Config(ConfigError),
    Copy(CopyError),
    Exclude(ExcludeError),
    Preserve(PreserveError),
    Validation(String),
    /// A required argument is absent.
    MissingArgument(String),
    /// A file the program itself uses, such as the configuration file.
    File {
        path: PathBuf,
        error: io::Error,
    },
    OperationCancelled,
    InvalidPath(PathBuf),
}

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    Parse(toml::de::Error),
    Read { path: PathBuf, error: io::Error },
    Invalid { path: PathBuf, reason: String },
    InvalidValue(String),
}

#[derive(Debug)]
pub enum CopyError {
    Io(io::Error),
    FileExists(PathBuf),
    PermissionDenied(PathBuf),
    InvalidSource(PathBuf),
    InvalidDestination(PathBuf),
    CopyFailed {
        source: PathBuf,
        destination: PathBuf,
        /// Decides the exit code.
        kind: io::ErrorKind,
        reason: String,
    },
    /// The checked copy would not have the owner, the access rules or the labels
    /// of the file that it replaces.
    AccessLost {
        source: PathBuf,
        destination: PathBuf,
        lost: Lost,
    },
    /// A system call failed on one path.
    Path {
        path: PathBuf,
        error: io::Error,
    },
    /// A directory was given without `-r`.
    NeedsRecursive(PathBuf),
    /// More than one file failed, or one of several.
    Several(Vec<CopyError>),
    ReflinkFailed {
        source: PathBuf,
        destination: PathBuf,
    },
    PreserveFailed(PreserveError),
    /// The user answered "no" to an overwrite prompt; like GNU cp the copy
    /// continues but the exit status becomes 1.
    OverwriteDeclined(PathBuf),
    /// These files would be replaced and nobody can be asked. Reported before
    /// anything is changed.
    NeedsConsent(Vec<PathBuf>),
}

impl CopyError {
    /// The error for a source that cannot be looked at.
    pub fn source(path: &Path, error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::InvalidSource(path.to_path_buf()),
            _ => Self::path(path, error),
        }
    }

    pub fn path(path: &Path, error: io::Error) -> Self {
        Self::Path {
            path: path.to_path_buf(),
            error,
        }
    }

    /// A refusal to carry out one step.
    pub fn refused(
        source: &Path,
        destination: &Path,
        kind: io::ErrorKind,
        reason: impl Into<String>,
    ) -> Self {
        Self::CopyFailed {
            source: source.to_path_buf(),
            destination: destination.to_path_buf(),
            kind,
            reason: reason.into(),
        }
    }

    /// The result of `attempted` items of which `errors` failed. The only item
    /// speaks for itself; otherwise the message has to say that others worked.
    pub fn all(mut errors: Vec<Self>, attempted: usize) -> CopyResult<()> {
        match errors.pop() {
            None => Ok(()),
            Some(only) if errors.is_empty() && attempted == 1 => Err(only),
            Some(last) => {
                errors.push(last);
                Err(Self::Several(errors))
            }
        }
    }

    /// The user stopped the program.
    pub fn interrupted() -> Self {
        Self::Io(io::Error::new(
            io::ErrorKind::Interrupted,
            "operation interrupted by the user",
        ))
    }

    /// Name the files that a bare I/O error belongs to. Other errors have
    /// their own paths already.
    pub fn at(self, source: &Path, destination: &Path) -> Self {
        let (kind, reason) = match self {
            Self::Io(error) if error.kind() != io::ErrorKind::Interrupted => {
                (error.kind(), error.to_string())
            }
            Self::PreserveFailed(error) => (error.kind(), error.to_string()),
            other => return other,
        };
        Self::CopyFailed {
            source: source.to_path_buf(),
            destination: destination.to_path_buf(),
            kind,
            reason,
        }
    }

    /// Name `destination` where the error names the temporary file `staged`.
    pub fn renamed(mut self, staged: &Path, destination: &Path) -> Self {
        if let Self::CopyFailed {
            destination: named, ..
        }
        | Self::ReflinkFailed {
            destination: named, ..
        } = &mut self
            && named == staged
        {
            *named = destination.to_path_buf();
        }
        self
    }

    /// The source and destination the error is about; the same path twice when
    /// it is about one.
    pub fn paths(&self) -> Option<(&Path, &Path)> {
        match self {
            Self::CopyFailed {
                source,
                destination,
                ..
            }
            | Self::AccessLost {
                source,
                destination,
                ..
            }
            | Self::ReflinkFailed {
                source,
                destination,
            } => Some((source, destination)),
            Self::FileExists(path)
            | Self::PermissionDenied(path)
            | Self::InvalidSource(path)
            | Self::InvalidDestination(path)
            | Self::NeedsRecursive(path)
            | Self::Path { path, .. } => Some((path, path)),
            _ => None,
        }
    }
}

impl PreserveError {
    pub fn kind(&self) -> io::ErrorKind {
        match self {
            Self::Io(error) => error.kind(),
            Self::UnsupportedAttribute(_) => io::ErrorKind::InvalidInput,
            Self::FailedToPreserve { .. } => io::ErrorKind::Other,
        }
    }
}

#[derive(Debug)]
pub enum ExcludeError {
    InvalidPattern(String),
    PatternCompilation(globset::Error),
}

#[derive(Debug)]
pub enum PreserveError {
    Io(io::Error),
    UnsupportedAttribute(String),
    FailedToPreserve { path: PathBuf, attribute: String },
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Io(e) => write!(f, "{e}"),
            CliError::Config(e) => write!(f, "configuration error: {e}"),
            CliError::Copy(e) => write!(f, "{e}"),
            CliError::Exclude(e) => write!(f, "{e}"),
            CliError::Preserve(e) => write!(f, "{e}"),
            CliError::Validation(msg) | CliError::MissingArgument(msg) => write!(f, "{msg}"),
            CliError::File { path, error } => write!(f, "`{}`: {error}", path.display()),
            CliError::OperationCancelled => write!(f, "operation canceled"),
            CliError::InvalidPath(path) => write!(f, "invalid path `{}`", path.display()),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "{e}"),
            ConfigError::Parse(e) => write!(f, "{}", e.message()),
            ConfigError::Read { path, error } => write!(f, "`{}`: {error}", path.display()),
            ConfigError::Invalid { path, reason } => write!(f, "`{}`: {reason}", path.display()),
            ConfigError::InvalidValue(msg) => write!(f, "invalid value: {msg}"),
        }
    }
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pair = |f: &mut fmt::Formatter<'_>, source: &Path, destination: &Path, what: &str| {
            write!(
                f,
                "`{}` to `{}`: {what}",
                source.display(),
                destination.display()
            )
        };
        match self {
            CopyError::Io(e) => write!(f, "{e}"),
            CopyError::OverwriteDeclined(path) => {
                write!(f, "not overwriting `{}`", path.display())
            }
            CopyError::NeedsConsent(paths) => write!(
                f,
                "{} would be overwritten, which needs `--yes` without `-i`; nothing was changed",
                match paths.len() {
                    1 => "1 existing file".to_string(),
                    count => format!("{count} existing files"),
                }
            ),
            CopyError::NeedsRecursive(path) => write!(
                f,
                "`{}` is a directory and `-r` was not given",
                path.display()
            ),
            CopyError::Several(errors) => match errors.len() {
                1 => write!(f, "1 item failed"),
                count => write!(f, "{count} items failed"),
            },
            CopyError::Path { path, error } => write!(f, "`{}`: {error}", path.display()),
            CopyError::FileExists(path) => write!(f, "`{}` already exists", path.display()),
            CopyError::PermissionDenied(path) => {
                write!(f, "`{}`: permission denied", path.display())
            }
            CopyError::InvalidSource(path) => {
                write!(f, "source `{}` does not exist", path.display())
            }
            CopyError::InvalidDestination(path) => {
                write!(f, "destination `{}` does not exist", path.display())
            }
            CopyError::CopyFailed {
                source,
                destination,
                reason,
                ..
            } => pair(f, source, destination, reason),
            CopyError::AccessLost {
                source,
                destination,
                lost: Lost { what, error },
            } => pair(
                f,
                source,
                destination,
                &format!(
                    "not replaced, because the checked copy would lose the {what}: {error}; \
                     `--remove-destination` replaces it anyway"
                ),
            ),
            CopyError::ReflinkFailed {
                source,
                destination,
            } => pair(f, source, destination, "reflink failed"),
            CopyError::PreserveFailed(e) => write!(f, "{e}"),
        }
    }
}

impl fmt::Display for ExcludeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExcludeError::InvalidPattern(pattern) => {
                write!(f, "invalid exclude pattern: {}", pattern)
            }
            ExcludeError::PatternCompilation(e) => write!(f, "invalid exclude pattern: {}", e),
        }
    }
}

impl fmt::Display for PreserveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PreserveError::Io(e) => write!(f, "{e}"),
            PreserveError::UnsupportedAttribute(attr) => {
                write!(f, "unsupported attribute: {}", attr)
            }
            PreserveError::FailedToPreserve { path, attribute } => {
                write!(
                    f,
                    "failed to preserve {} for `{}`",
                    attribute,
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CliError::Io(e) => Some(e),
            CliError::Config(e) => Some(e),
            CliError::Copy(e) => Some(e),
            CliError::Exclude(e) => Some(e),
            CliError::Preserve(e) => Some(e),
            _ => None,
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Io(e) => Some(e),
            ConfigError::Parse(e) => Some(e),
            _ => None,
        }
    }
}

impl std::error::Error for CopyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CopyError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl std::error::Error for ExcludeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ExcludeError::PatternCompilation(e) => Some(e),
            _ => None,
        }
    }
}

impl std::error::Error for PreserveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PreserveError::Io(e) => Some(e),
            _ => None,
        }
    }
}

// Conversion traits
impl From<io::Error> for CliError {
    fn from(e: io::Error) -> Self {
        CliError::Io(e)
    }
}

impl From<ConfigError> for CliError {
    fn from(e: ConfigError) -> Self {
        CliError::Config(e)
    }
}

impl From<CopyError> for CliError {
    fn from(e: CopyError) -> Self {
        CliError::Copy(e)
    }
}

impl From<ExcludeError> for CliError {
    fn from(e: ExcludeError) -> Self {
        CliError::Exclude(e)
    }
}

impl From<PreserveError> for CliError {
    fn from(e: PreserveError) -> Self {
        CliError::Preserve(e)
    }
}

impl From<PreserveError> for CopyError {
    fn from(e: PreserveError) -> Self {
        CopyError::PreserveFailed(e)
    }
}

impl CopyError {
    pub fn kind(&self) -> io::ErrorKind {
        match self {
            CopyError::Io(e) => e.kind(),
            CopyError::FileExists(_) => io::ErrorKind::AlreadyExists,
            CopyError::NeedsConsent(_) => io::ErrorKind::AlreadyExists,
            CopyError::PermissionDenied(_) => io::ErrorKind::PermissionDenied,
            CopyError::InvalidSource(_) => io::ErrorKind::NotFound,
            CopyError::InvalidDestination(_) => io::ErrorKind::NotFound,
            CopyError::CopyFailed { kind, .. } => *kind,
            CopyError::AccessLost { lost, .. } => lost.error.kind(),
            CopyError::Path { error, .. } => error.kind(),
            CopyError::NeedsRecursive(_) => io::ErrorKind::InvalidInput,
            // One exit code for all: the shared cause, if there is one. Never
            // a usage error, which promises that nothing was changed.
            CopyError::Several(errors) => match errors.split_first() {
                Some((first, rest))
                    if first.kind() != io::ErrorKind::InvalidInput
                        && rest.iter().all(|e| e.kind() == first.kind()) =>
                {
                    first.kind()
                }
                _ => io::ErrorKind::Other,
            },
            CopyError::ReflinkFailed { .. } => io::ErrorKind::Unsupported,
            CopyError::PreserveFailed(e) => e.kind(),
            CopyError::OverwriteDeclined(_) => io::ErrorKind::Other,
        }
    }
}

impl From<io::Error> for CopyError {
    fn from(e: io::Error) -> Self {
        CopyError::Io(e)
    }
}

impl From<io::Error> for ConfigError {
    fn from(e: io::Error) -> Self {
        ConfigError::Io(e)
    }
}

impl From<toml::de::Error> for ConfigError {
    fn from(e: toml::de::Error) -> Self {
        ConfigError::Parse(e)
    }
}

impl From<globset::Error> for ExcludeError {
    fn from(e: globset::Error) -> Self {
        ExcludeError::PatternCompilation(e)
    }
}

impl From<io::Error> for PreserveError {
    fn from(e: io::Error) -> Self {
        PreserveError::Io(e)
    }
}

// Result type alias
pub type CliResult<T> = Result<T, CliError>;
pub type ConfigResult<T> = Result<T, ConfigError>;
pub type CopyResult<T> = Result<T, CopyError>;
pub type ExcludeResult<T> = Result<T, ExcludeError>;
pub type PreserveResult<T> = Result<T, PreserveError>;
