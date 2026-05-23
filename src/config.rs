use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::{SpottyError, SpottyResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub blog_id: String,
    #[serde(default)]
    pub default_labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub dir: PathBuf,
    pub config: PathBuf,
    pub credentials: PathBuf,
}

pub fn paths() -> SpottyResult<Paths> {
    let dirs = ProjectDirs::from("", "", "spotty").ok_or_else(|| {
        SpottyError::Generic("unable to resolve a config directory for this platform".into())
    })?;
    let dir = dirs.config_dir().to_path_buf();
    Ok(Paths {
        config: dir.join("config.toml"),
        credentials: dir.join("credentials.toml"),
        dir,
    })
}

pub fn load_config(path: &Path) -> SpottyResult<Config> {
    let bytes = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(SpottyError::ConfigMissing(format!(
                "config file not found at {}; run `spotty init` first",
                path.display()
            )));
        }
        Err(e) => {
            return Err(SpottyError::ConfigInvalid(format!(
                "cannot read config {}: {e}",
                path.display()
            )))
        }
    };
    toml::from_str(&bytes).map_err(|e| {
        SpottyError::ConfigInvalid(format!("config {} is malformed: {e}", path.display()))
    })
}

pub fn load_credentials(path: &Path) -> SpottyResult<Credentials> {
    let bytes = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(SpottyError::ConfigMissing(format!(
                "credentials file not found at {}; run `spotty init` first",
                path.display()
            )));
        }
        Err(e) => {
            return Err(SpottyError::ConfigInvalid(format!(
                "cannot read credentials {}: {e}",
                path.display()
            )))
        }
    };
    toml::from_str(&bytes).map_err(|e| {
        SpottyError::ConfigInvalid(format!(
            "credentials {} are malformed: {e}",
            path.display()
        ))
    })
}

pub fn write_config(path: &Path, cfg: &Config) -> SpottyResult<()> {
    ensure_parent(path)?;
    let toml_str = toml::to_string_pretty(cfg).map_err(|e| {
        SpottyError::Generic(format!("could not serialize config: {e}"))
    })?;
    fs::write(path, toml_str)
        .map_err(|e| SpottyError::Generic(format!("could not write config {}: {e}", path.display())))
}

/// Write the credentials file with 0600 permissions on Unix.
pub fn write_credentials(path: &Path, creds: &Credentials) -> SpottyResult<()> {
    ensure_parent(path)?;
    let toml_str = toml::to_string_pretty(creds).map_err(|e| {
        SpottyError::Generic(format!("could not serialize credentials: {e}"))
    })?;

    // Create with restrictive permissions on Unix from the start where possible.
    #[cfg(unix)]
    {
        use std::fs::OpenOptions;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| {
                SpottyError::Generic(format!(
                    "could not create credentials {}: {e}",
                    path.display()
                ))
            })?;
        f.write_all(toml_str.as_bytes()).map_err(|e| {
            SpottyError::Generic(format!(
                "could not write credentials {}: {e}",
                path.display()
            ))
        })?;
        // Defensive: force-set the mode in case the file already existed with looser perms.
        let mut perm = fs::metadata(path)
            .map_err(|e| SpottyError::Generic(format!("could not stat {}: {e}", path.display())))?
            .permissions();
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(0o600);
        fs::set_permissions(path, perm).map_err(|e| {
            SpottyError::Generic(format!(
                "could not set permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    {
        fs::write(path, toml_str).map_err(|e| {
            SpottyError::Generic(format!(
                "could not write credentials {}: {e}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn ensure_parent(path: &Path) -> SpottyResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            SpottyError::Generic(format!(
                "could not create directory {}: {e}",
                parent.display()
            ))
        })?;
    }
    Ok(())
}
