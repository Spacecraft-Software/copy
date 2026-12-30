// Implements: CPY-SRS-058, CPY-SRS-059, CPY-SRS-060

use super::schema::{Config, PartialConfig};
use crate::error::{ConfigError, ConfigResult};
use std::fs;
use std::path::{Path, PathBuf};

/// The directory of the user's configuration files.
///
/// It is the same on every system, as the manual says, and all programs share
/// the theme declaration in it. `dirs::config_dir` is another one on macOS.
pub fn user_directory() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(dirs::home_dir()?.join(".config")))
}

pub fn find_config_files() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let project_config = PathBuf::from("./copyconfig.toml");
    if project_config.exists() {
        paths.push(project_config);
    }
    if let Some(config_dir) = user_directory() {
        let user_config = config_dir.join("copy").join("copyconfig.toml");
        if user_config.exists() {
            paths.push(user_config);
        }
    }
    #[cfg(unix)]
    {
        let system_config = PathBuf::from("/etc/copy/copyconfig.toml");
        if system_config.exists() {
            paths.push(system_config);
        }
    }
    paths
}

pub fn load_config_file(path: &Path) -> ConfigResult<Config> {
    let mut config = Config::default();
    config.merge_partial(read_partial(path)?);
    Ok(config)
}

fn read_partial(path: &Path) -> ConfigResult<PartialConfig> {
    let contents = fs::read_to_string(path).map_err(|error| ConfigError::Read {
        path: path.to_path_buf(),
        error,
    })?;
    toml::from_str(&contents).map_err(|error| {
        let line = error
            .span()
            .and_then(|span| contents.get(..span.start))
            .map_or(1, |before| before.matches('\n').count() + 1);
        ConfigError::Invalid {
            path: path.to_path_buf(),
            reason: format!("line {line}: {}", error.message().replace('\n', ", ")),
        }
    })
}

/// Load and merge all config files (reverse priority: system < user < project)
pub fn load_config() -> ConfigResult<Config> {
    let mut config = Config::default();

    for path in merge_ordered_config_files() {
        config.merge_partial(read_partial(&path)?);
    }

    Ok(config)
}

fn merge_ordered_config_files() -> Vec<PathBuf> {
    let mut paths = Vec::new();

    #[cfg(unix)]
    {
        let system = PathBuf::from("/etc/copy/copyconfig.toml");
        if system.exists() {
            paths.push(system);
        }
    }

    if let Some(config_dir) = user_directory() {
        let user = config_dir.join("copy").join("copyconfig.toml");
        if user.exists() {
            paths.push(user);
        }
    }

    let project = PathBuf::from("./copyconfig.toml");
    if project.exists() {
        paths.push(project);
    }

    paths
}
