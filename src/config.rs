//! Settings (`~/.config/ricebale/config.toml`) and rice/skin selection.
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    /// Follow the active RiceBowl rice.
    #[default]
    System,
    Windows10,
    Luna,
    Macos,
    /// Original noir-comic skin.
    Phantom,
}

impl Theme {
    pub const OFFERED: [Self; 5] = [
        Self::System,
        Self::Windows10,
        Self::Luna,
        Self::Macos,
        Self::Phantom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System (follow rice)",
            Self::Windows10 => "Windows 10",
            Self::Luna => "Luna",
            Self::Macos => "Mac",
            Self::Phantom => "Phantom",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name
            .trim()
            .to_ascii_lowercase()
            .replace(['_', ' '], "-")
            .as_str()
        {
            "system" | "default" => Some(Self::System),
            "windows10" | "windows-10" | "win10" | "10" | "cobalt" => Some(Self::Windows10),
            "xp" | "xp-luna" | "windows-xp" | "windowsxp" | "luna" => Some(Self::Luna),
            "macos" | "mac-os" | "mac" | "macrice" | "meridian" => Some(Self::Macos),
            "phantom" | "noir" | "noir-comic" => Some(Self::Phantom),
            _ => None,
        }
    }

    /// Strict mapping of a RiceBowl recipe id (from `.active-recipe`) to a skin.
    pub fn from_recipe_id(id: &str) -> Option<Self> {
        match id {
            "win10" => Some(Self::Windows10),
            "xp-luna-columns" | "xp-luna" => Some(Self::Luna),
            "meridian" => Some(Self::Macos),
            "phantom" => Some(Self::Phantom),
            _ => None,
        }
    }

    pub fn resolve(self, detected: Option<Self>) -> Self {
        match self {
            Self::System => detected
                .filter(|t| *t != Self::System)
                .unwrap_or(Self::Windows10),
            concrete => concrete,
        }
    }
}

/// Detect the active RiceBowl rice:
/// 1. Explicit overrides `RICEBOWL_RICE` / `RICEBOWL_THEME`.
/// 2. Live RiceBowl selection file `ricebowl/recipes/.active-recipe`.
/// 3. Live `base_theme` from `RICEBOWL_RICEFIELD_THEME_FILE`.
/// 4. Fallback `RICEBOWL_DE_RECIPE` (exported at login; may be stale after runtime switch).
pub fn detect_rice() -> Option<Theme> {
    for key in ["RICEBOWL_RICE", "RICEBOWL_THEME"] {
        if let Ok(val) = env::var(key)
            && let Some(theme) = Theme::parse(&val).filter(|t| *t != Theme::System)
        {
            return Some(theme);
        }
    }
    if let Some(active) = crate::active_theme::load()
        && let Some(theme) = Theme::parse(&active.base_theme).filter(|t| *t != Theme::System)
    {
        return Some(theme);
    }
    detect_rice_from(
        |key| env::var(key).ok(),
        |path| fs::read_to_string(path).ok(),
        read_active_recipe,
    )
}

/// Maximum accepted size of the `.active-recipe` selection file.
const ACTIVE_RECIPE_MAX_BYTES: u64 = 2048;

/// Path of the RiceBowl selection file, from an injectable environment.
pub fn active_recipe_path(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(base) = var("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(base);
        if base.is_absolute() {
            return Some(base.join("ricebowl/recipes/.active-recipe"));
        }
    }
    let home = var("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".config/ricebowl/recipes/.active-recipe"))
}

/// Reads the selection file only if it is a regular file (no symlink) owned by the
/// current user, not accessible to group/other and at most 2 KiB.
pub fn read_checked_file(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).ok()?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let euid = unsafe { libc::geteuid() };
    if !meta.file_type().is_file()
        || meta.uid() != euid
        || meta.mode() & 0o077 != 0
        || meta.len() > ACTIVE_RECIPE_MAX_BYTES
    {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn read_active_recipe() -> Option<String> {
    read_checked_file(&active_recipe_path(|k| env::var(k).ok())?)
}

/// Minimal strict extraction of `"active":"<id>"` from the selection file (no JSON crate).
pub fn parse_active_recipe(text: &str) -> Option<String> {
    let text = text.trim();
    if !(text.starts_with('{') && text.ends_with('}')) {
        return None;
    }
    let mut from = 0;
    while let Some(pos) = text[from..].find("\"active\"") {
        let after = from + pos + "\"active\"".len();
        from = after;
        let rest = text[after..].trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start().strip_prefix('"')?;
        let id = &rest[..rest.find('"')?];
        let mut chars = id.chars();
        let valid = (2..=32).contains(&id.len())
            && chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        return valid.then(|| id.to_owned());
    }
    None
}

pub fn detect_rice_from(
    var: impl Fn(&str) -> Option<String>,
    read: impl Fn(&str) -> Option<String>,
    active_recipe: impl Fn() -> Option<String>,
) -> Option<Theme> {
    for key in ["RICEBOWL_RICE", "RICEBOWL_THEME"] {
        if let Some(theme) = var(key)
            .and_then(|v| Theme::parse(&v))
            .filter(|t| *t != Theme::System)
        {
            return Some(theme);
        }
    }
    if let Some(theme) = active_recipe()
        .and_then(|text| parse_active_recipe(&text))
        .and_then(|id| Theme::from_recipe_id(&id))
    {
        return Some(theme);
    }
    if let Some(theme) = var("RICEBOWL_RICEFIELD_THEME_FILE")
        .and_then(|file| read(&file))
        .and_then(|source| {
            source.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == "base_theme")
                    .then(|| Theme::parse(value.trim().trim_matches('"')))
                    .flatten()
                    .filter(|t| *t != Theme::System)
            })
        })
    {
        return Some(theme);
    }
    var("RICEBOWL_DE_RECIPE")
        .and_then(|v| Theme::parse(&v))
        .filter(|t| *t != Theme::System)
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    Auto,
    English,
    German,
    Romanian,
    French,
    Spanish,
    Italian,
    Portuguese,
    Dutch,
    Polish,
}

impl Language {
    pub const ALL: [Self; 10] = [
        Self::Auto,
        Self::English,
        Self::German,
        Self::Romanian,
        Self::French,
        Self::Spanish,
        Self::Italian,
        Self::Portuguese,
        Self::Dutch,
        Self::Polish,
    ];

    pub const fn native_label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Romanian => "Română",
            Self::French => "Français",
            Self::Spanish => "Español",
            Self::Italian => "Italiano",
            Self::Portuguese => "Português",
            Self::Dutch => "Nederlands",
            Self::Polish => "Polski",
        }
    }

    pub const fn is_partial(self) -> bool {
        matches!(
            self,
            Self::French
                | Self::Spanish
                | Self::Italian
                | Self::Portuguese
                | Self::Dutch
                | Self::Polish
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

pub fn resolve_dark(
    appearance: Appearance,
    system: Option<bool>,
    fallback: impl FnOnce() -> bool,
) -> bool {
    match appearance {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::Auto => system.unwrap_or_else(fallback),
    }
}

pub fn env_prefers_dark(var: impl Fn(&str) -> Option<String>) -> Option<bool> {
    if let Some(scheme) = var("RICEBOWL_COLOR_SCHEME").filter(|v| !v.trim().is_empty()) {
        let scheme = scheme.trim().to_ascii_lowercase();
        return Some(scheme == "prefer-dark" || scheme == "dark");
    }
    var("GTK_THEME")
        .filter(|v| !v.is_empty())
        .map(|v| {
            v.to_ascii_lowercase().ends_with(":dark") || v.to_ascii_lowercase().ends_with("-dark")
        })
        .filter(|dark| *dark)
}

pub const CONFIG_VERSION: u32 = 1;
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub config_version: u32,
    pub theme: Theme,
    pub language: Language,
    pub appearance: Appearance,
    pub recent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            theme: Theme::System,
            language: Language::Auto,
            appearance: Appearance::Auto,
            recent: Vec::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let Ok(path) = config_file() else {
            return Self::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let table: toml::Table = toml::from_str(text).ok()?;
        let mut settings: Self = table.try_into().ok()?;
        settings.config_version = CONFIG_VERSION;
        settings.recent.truncate(MAX_RECENT);
        Some(settings)
    }

    pub fn save(&self) -> io::Result<()> {
        let path = config_file()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(path, text)
    }
}

pub fn config_file() -> io::Result<PathBuf> {
    if let Some(base) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(base);
        if base.is_absolute() {
            return Ok(base.join("ricebale/config.toml"));
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "XDG_CONFIG_HOME must be absolute",
        ));
    }
    let home = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(PathBuf::from(home).join(".config/ricebale/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_profile_beats_stale_de_recipe_and_explicit_beats_both() {
        let live_and_stale = |k: &str| match k {
            "RICEBOWL_RICEFIELD_THEME_FILE" => Some("/run/rf.toml".to_owned()),
            "RICEBOWL_DE_RECIPE" => Some("meridian".to_owned()),
            _ => None,
        };
        assert_eq!(
            detect_rice_from(
                live_and_stale,
                |_| Some("base_theme = \"xp-luna\"\n".to_owned()),
                || None
            ),
            Some(Theme::Luna)
        );
        let explicit = |k: &str| match k {
            "RICEBOWL_RICE" => Some("cobalt".to_owned()),
            "RICEBOWL_RICEFIELD_THEME_FILE" => Some("/run/rf.toml".to_owned()),
            _ => None,
        };
        assert_eq!(
            detect_rice_from(
                explicit,
                |_| Some("base_theme = \"xp-luna\"\n".to_owned()),
                || None
            ),
            Some(Theme::Windows10)
        );
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Theme::Macos,
            recent: vec!["/tmp/a.zip".into()],
            ..Settings::default()
        };
        let toml_text = toml::to_string_pretty(&s).unwrap();
        assert_eq!(Settings::parse(&toml_text).unwrap(), s);
        assert_eq!(Settings::parse("= broken"), None);
    }

    #[test]
    fn explicit_appearance_beats_system() {
        assert!(!resolve_dark(Appearance::Light, Some(true), || true));
        assert!(resolve_dark(Appearance::Dark, Some(false), || false));
        assert!(resolve_dark(Appearance::Auto, Some(true), || false));
    }

    const SEL: &str =
        r#"{"schema_version":2,"active":"phantom","previous":"win10","active_sha256":"ab"}"#;

    #[test]
    fn phantom_parses_and_round_trips() {
        for name in ["phantom", "noir", "Noir-Comic"] {
            assert_eq!(Theme::parse(name), Some(Theme::Phantom));
        }
        assert_eq!(Theme::Phantom.label(), "Phantom");
        assert!(Theme::OFFERED.contains(&Theme::Phantom));
        let s = Settings {
            theme: Theme::Phantom,
            ..Settings::default()
        };
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(text.contains("theme = \"phantom\""));
        assert_eq!(Settings::parse(&text).unwrap(), s);
    }

    #[test]
    fn active_recipe_maps_ids() {
        for (id, theme) in [
            ("win10", Theme::Windows10),
            ("xp-luna-columns", Theme::Luna),
            ("xp-luna", Theme::Luna),
            ("meridian", Theme::Macos),
            ("phantom", Theme::Phantom),
        ] {
            let text = format!("{{\"schema_version\":1,\"active\":\"{id}\",\"previous\":\"x\"}}");
            let got = detect_rice_from(|_| None, |_| None, || Some(text.clone()));
            assert_eq!(got, Some(theme), "{id}");
        }
        let unknown = "{\"active\":\"other\"}".to_owned();
        assert_eq!(
            detect_rice_from(|_| None, |_| None, || Some(unknown.clone())),
            None
        );
    }

    #[test]
    fn active_recipe_precedence() {
        let vars = |k: &str| match k {
            "RICEBOWL_RICEFIELD_THEME_FILE" => Some("/run/rf.toml".to_owned()),
            "RICEBOWL_DE_RECIPE" => Some("meridian".to_owned()),
            _ => None,
        };
        let profile = |_: &str| Some("base_theme = \"win7\"\n".to_owned());
        let got = detect_rice_from(vars, profile, || Some(SEL.to_owned()));
        assert_eq!(got, Some(Theme::Phantom));
        let explicit = |k: &str| (k == "RICEBOWL_RICE").then(|| "cobalt".to_owned());
        let got = detect_rice_from(explicit, |_| None, || Some(SEL.to_owned()));
        assert_eq!(got, Some(Theme::Windows10));
        let de = |k: &str| (k == "RICEBOWL_DE_RECIPE").then(|| "phantom".to_owned());
        assert_eq!(
            detect_rice_from(de, |_| None, || None),
            Some(Theme::Phantom)
        );
    }

    #[test]
    fn malformed_active_recipe_is_ignored() {
        for bad in [
            "",
            "garbage",
            "{\"active\":\"Phantom\"}",
            "{\"active\":\"p\"}",
            "{\"active\":phantom}",
            "{\"previous\":\"phantom\"}",
            "{\"active\":\"phantom\"",
        ] {
            assert_eq!(parse_active_recipe(bad), None, "{bad:?}");
        }
        assert_eq!(parse_active_recipe(SEL).as_deref(), Some("phantom"));
    }

    #[test]
    fn active_recipe_file_checks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = env::temp_dir().join(format!("ricebale-ar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ok");
        fs::write(&file, SEL).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_checked_file(&file).as_deref(), Some(SEL));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(read_checked_file(&file), None, "group/other readable");
        let big = dir.join("big");
        fs::write(&big, " ".repeat(3000)).unwrap();
        fs::set_permissions(&big, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_checked_file(&big), None, "oversized");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("link");
        symlink(&file, &link).unwrap();
        assert_eq!(read_checked_file(&link), None, "symlink");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_recipe_path_rules() {
        let xdg = |k: &str| (k == "XDG_CONFIG_HOME").then(|| "/x/cfg".to_owned());
        assert_eq!(
            active_recipe_path(xdg),
            Some(PathBuf::from("/x/cfg/ricebowl/recipes/.active-recipe"))
        );
        let rel = |k: &str| match k {
            "XDG_CONFIG_HOME" => Some("rel".to_owned()),
            "HOME" => Some("/home/u".to_owned()),
            _ => None,
        };
        assert_eq!(
            active_recipe_path(rel),
            Some(PathBuf::from(
                "/home/u/.config/ricebowl/recipes/.active-recipe"
            ))
        );
    }
}
