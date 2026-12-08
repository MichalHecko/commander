use crate::fs::SortBy;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub light: bool,
    pub show_hidden: bool,
    pub window: Option<(f32, f32)>,
    /// UI zoom, 1.0 = 100 %.
    pub zoom: Option<f32>,
    pub panels: Vec<PanelCfg>,
    pub active: usize,
    /// Tree of bookmarks; plain paths from older versions still load.
    pub bookmarks: Vec<crate::places::Bookmark>,
    /// Command for F4, e.g. "code" or "gnome-text-editor". Default: system association.
    pub editor: Option<String>,
    /// Command for F9, started in the panel's folder. Default: a per-OS guess.
    pub terminal: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct PanelCfg {
    pub tabs: Vec<TabCfg>,
    pub active: usize,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct TabCfg {
    pub path: PathBuf,
    #[serde(default)]
    pub sort: SortBy,
    #[serde(default = "yes")]
    pub asc: bool,
}

fn yes() -> bool {
    true
}

pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("commander")
}

impl Config {
    /// Defaults when there is no file. A file that cannot be read or parsed is kept as
    /// `config.json.bak` and the problem returned, so settings are never lost silently.
    pub fn load() -> (Self, Option<String>) {
        load_from(&dir().join("config.json"))
    }

    /// Write to a temp file and rename, so a crash never leaves half a config.
    pub fn save(&self) {
        let d = dir();
        let tmp = d.join("config.json.tmp");
        let ok = std::fs::create_dir_all(&d).is_ok()
            && serde_json::to_vec_pretty(self).is_ok_and(|b| std::fs::write(&tmp, b).is_ok())
            && std::fs::rename(&tmp, d.join("config.json")).is_ok();
        if !ok {
            eprintln!("commander: could not save config to {}", d.display());
        }
    }
}

fn load_from(path: &Path) -> (Config, Option<String>) {
    let parsed = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), None),
        Err(e) => Err(e.to_string()),
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
    };
    match parsed {
        Ok(c) => (c, None),
        Err(e) => {
            let bak = path.with_extension("json.bak");
            let kept = std::fs::copy(path, &bak).is_ok();
            let note = if kept { format!(" Your file was kept as {}.", bak.display()) } else { String::new() };
            (Config::default(), Some(format!("Settings not loaded, {}: {e}.{note}", path.display())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_config_is_kept_and_reported() {
        let d = std::env::temp_dir().join(format!("cmdr-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("config.json");
        std::fs::write(&p, "{ broken").unwrap();
        let (c, err) = load_from(&p);
        assert!(c.bookmarks.is_empty() && err.is_some());
        assert_eq!(std::fs::read_to_string(d.join("config.json.bak")).unwrap(), "{ broken");
        assert!(load_from(&d.join("missing.json")).1.is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
