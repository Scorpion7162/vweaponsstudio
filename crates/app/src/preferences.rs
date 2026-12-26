use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    Carbon,
    Black,
    Light,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub camera: Option<[f32; 5]>,
    pub pane_widths: [f32; 2],
    pub pane_hidden: [bool; 2],
    pub profiles: Vec<ExportProfile>,
    pub theme: Theme,
    pub accent: u32,
    pub compact: bool,
    pub codewalker: Option<PathBuf>,
    pub fxserver: Option<PathBuf>,
    pub projects: Option<PathBuf>,
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    pub autosave_seconds: u16,
    pub backup_seconds: u16,
    pub backup_count: usize,
    pub author: String,
    pub prefix: String,
    pub pair_textures: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            camera: None,
            pane_widths: [244., 320.],
            pane_hidden: [false; 2],
            profiles: Vec::new(),
            theme: Theme::Carbon,
            accent: 0xf97316,
            compact: false,
            codewalker: None,
            fxserver: None,
            projects: None,
            mcp_enabled: false,
            mcp_port: 38121,
            autosave_seconds: 2,
            backup_seconds: 0,
            backup_count: 5,
            author: String::new(),
            prefix: "WEAPON_".into(),
            pair_textures: true,
        }
    }
}

impl Preferences {
    pub fn load() -> Self {
        let mut settings: Self = super::recent_file()
            .map(|file| file.with_file_name("settings.json"))
            .and_then(|path| vweapons_core::read_document(&path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        settings.normalize();
        settings
    }
    fn normalize(&mut self) {
        self.backup_count = self.backup_count.min(100);
        self.profiles.truncate(5);
        if self.mcp_port < 1024 {
            self.mcp_enabled = false;
            self.mcp_port = Self::default().mcp_port;
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = super::recent_file()
            .context("Windows settings folder is unavailable")?
            .with_file_name("settings.json");
        let directory = path.parent().context("Missing settings directory")?;
        fs::create_dir_all(directory)?;
        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
        staged.write_all(&serde_json::to_vec_pretty(self)?)?;
        staged.persist(path)?;
        Ok(())
    }

    pub fn codewalker_path(&self) -> Option<PathBuf> {
        self.codewalker
            .as_deref()
            .filter(|path| path.is_file())
            .map(Path::to_owned)
            .or_else(|| {
                std::env::var_os("PATH").and_then(|paths| {
                    std::env::split_paths(&paths)
                        .map(|path| path.join("CodeWalker.exe"))
                        .find(|path| path.is_file())
                })
            })
    }

    pub fn project_dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        if let Some(path) = self.projects.as_ref().filter(|path| path.is_dir()) {
            dialog.set_directory(path)
        } else {
            dialog
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Port,
    Autosave,
    BackupInterval,
    Backups,
    Author,
    Prefix,
}

impl Field {
    pub fn value(self, settings: &Preferences) -> String {
        match self {
            Self::Port => settings.mcp_port.to_string(),
            Self::Autosave => settings.autosave_seconds.to_string(),
            Self::BackupInterval => settings.backup_seconds.to_string(),
            Self::Backups => settings.backup_count.to_string(),
            Self::Author => settings.author.clone(),
            Self::Prefix => settings.prefix.clone(),
        }
    }

    pub fn apply(self, settings: &mut Preferences, input: &str) -> Result<()> {
        let input = input.trim();
        match self {
            Self::Port => {
                let port = input
                    .parse()
                    .context("Enter a port between 1024 and 65535")?;
                ensure!(port >= 1024, "Enter a port between 1024 and 65535");
                settings.mcp_port = port;
            }
            Self::Autosave => {
                settings.autosave_seconds =
                    input.parse().context("Enter a whole number of seconds")?
            }
            Self::BackupInterval => {
                settings.backup_seconds =
                    input.parse().context("Enter a whole number of seconds")?
            }
            Self::Backups => {
                let count = input
                    .parse()
                    .context("Enter a backup count between 0 and 100")?;
                ensure!(count <= 100, "Keep at most 100 backups");
                settings.backup_count = count;
            }
            Self::Author => settings.author = input.into(),
            Self::Prefix => {
                let prefix = input.to_ascii_uppercase();
                ensure!(
                    prefix.starts_with("WEAPON_")
                        && prefix
                            .bytes()
                            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == b'_'),
                    "Use a prefix beginning with WEAPON_"
                );
                settings.prefix = prefix;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_stored_values_cannot_request_unbounded_work() {
        let mut p = Preferences {
            backup_count: usize::MAX,
            mcp_enabled: true,
            mcp_port: 0,
            profiles: (0..7)
                .map(|i| ExportProfile {
                    path: i.to_string().into(),
                    zip: false,
                    inventory: false,
                    names: false,
                })
                .collect(),
            ..Default::default()
        };
        p.normalize();
        assert_eq!(p.backup_count, 100);
        assert!(!p.mcp_enabled);
        assert_eq!(p.mcp_port, 38121);
        assert!(
            p.profiles
                .iter()
                .map(|v| &v.path)
                .eq(["0", "1", "2", "3", "4"].iter().map(Path::new))
        );
    }

    #[test]
    fn invalid_values_leave_the_last_valid_settings_intact() -> Result<()> {
        let mut prefs = Preferences::default();
        for (field, valid, invalid) in [
            (Field::Port, "1024", "1023"),
            (Field::Backups, "100", "101"),
            (Field::Autosave, "0", "-1"),
            (Field::BackupInterval, "65535", "65536"),
            (Field::Prefix, "weapon_demo_", "bad prefix"),
        ] {
            field.apply(&mut prefs, valid)?;
            assert!(field.apply(&mut prefs, invalid).is_err());
            assert_eq!(field.value(&prefs), valid.to_ascii_uppercase());
        }
        Field::Author.apply(&mut prefs, "  Example  ")?;
        assert_eq!(prefs.author, "Example");
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportProfile {
    pub path: PathBuf,
    pub zip: bool,
    pub inventory: bool,
    pub names: bool,
}
