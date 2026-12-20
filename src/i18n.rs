//! Tiny string table: English text is the key, German is looked up.
//! German uses the formal "Sie".
use crate::config::Language;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    pub fn resolve(setting: Language) -> Self {
        Self::resolve_with(setting, |k| std::env::var(k).ok())
    }

    pub fn resolve_with(setting: Language, var: impl Fn(&str) -> Option<String>) -> Self {
        match setting {
            Language::English => Self::En,
            Language::German => Self::De,
            Language::Auto => {
                let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
                    .iter()
                    .find_map(|k| var(k).filter(|v| !v.is_empty()))
                    .unwrap_or_default();
                if locale.to_ascii_lowercase().starts_with("de") {
                    Self::De
                } else {
                    Self::En
                }
            }
        }
    }
}

pub fn tr(lang: Lang, key: &str) -> &str {
    if lang == Lang::En {
        return key;
    }
    German
        .iter()
        .find(|(en, _)| *en == key)
        .map_or(key, |(_, de)| de)
}

pub fn shortcut_label(shortcut: &str, german: bool) -> String {
    if !german {
        return shortcut.to_owned();
    }
    shortcut
        .replace("Ctrl", "Strg")
        .replace("Shift", "Umschalt")
        .replace("Del", "Entf")
}

pub fn has_german(key: &str) -> bool {
    German.iter().any(|(en, _)| *en == key)
}

#[allow(non_upper_case_globals)]
static German: &[(&str, &str)] = &[
    ("File", "Datei"),
    ("Edit", "Bearbeiten"),
    ("View", "Ansicht"),
    ("Help", "Hilfe"),
    ("Open", "Öffnen"),
    ("Open...", "Öffnen..."),
    ("Open archive", "Archiv öffnen"),
    ("Extract", "Entpacken"),
    ("Extract all", "Alle entpacken"),
    ("Extract selected", "Auswahl entpacken"),
    ("Extract to folder", "In Ordner entpacken"),
    ("New archive", "Neues Archiv"),
    ("Create archive", "Archiv erstellen"),
    ("Create", "Erstellen"),
    ("Format", "Format"),
    ("Output file", "Ausgabedatei"),
    ("Source folder or file", "Quellordner oder -datei"),
    ("Folder", "Ordner"),
    ("Up", "Nach oben"),
    ("Root", "Wurzel"),
    ("Filter...", "Filtern..."),
    ("Name", "Name"),
    ("Size", "Größe"),
    ("Compressed", "Komprimiert"),
    ("Ratio", "Rate"),
    ("Items", "Einträge"),
    ("Uncompressed", "Unkomprimiert"),
    ("Archive size", "Archivgröße"),
    ("Compression", "Komprimierung"),
    ("No archive open", "Kein Archiv geöffnet"),
    (
        "Open a ZIP, TAR, TAR.GZ or 7z archive.",
        "Öffnen Sie ein ZIP-, TAR-, TAR.GZ- oder 7z-Archiv.",
    ),
    ("Open an archive first.", "Öffnen Sie zuerst ein Archiv."),
    (
        "Select an entry first.",
        "Wählen Sie zuerst einen Eintrag aus.",
    ),
    ("Extracted files:", "Entpackte Dateien:"),
    ("Created archive:", "Erstelltes Archiv:"),
    (
        "Could not open archive",
        "Archiv konnte nicht geöffnet werden",
    ),
    (
        "Could not extract archive",
        "Archiv konnte nicht entpackt werden",
    ),
    (
        "Could not create archive",
        "Archiv konnte nicht erstellt werden",
    ),
    ("Skin", "Darstellung"),
    ("Appearance", "Erscheinungsbild"),
    (
        "Automatic (follow desktop)",
        "Automatisch (folgt dem Desktop)",
    ),
    ("Light", "Hell"),
    ("Dark", "Dunkel"),
    ("Language", "Sprache"),
    ("Automatic", "Automatisch"),
    ("English", "Englisch"),
    ("German", "Deutsch"),
    ("Windows 10", "Windows 10"),
    ("Luna", "Luna"),
    ("Mac", "Mac"),
    ("Phantom", "Phantom"),
    ("System (follow rice)", "System (folgt dem Rice)"),
    ("More", "Mehr"),
    ("About RiceBale", "Über RiceBale"),
    ("Keyboard shortcuts", "Tastenkürzel"),
    ("Quit", "Beenden"),
    ("Close", "Schließen"),
    ("Cancel", "Abbrechen"),
    ("OK", "OK"),
    ("Error", "Fehler"),
    (
        "A small riceable archive manager for RiceBowl.",
        "Eine kleine, riceable Archivverwaltung für RiceBowl.",
    ),
    (
        "The Luna skin has no dark variant, like Windows XP.",
        "Die Luna-Darstellung hat wie Windows XP keine dunkle Variante.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_and_checks_duplicates() {
        assert_eq!(tr(Lang::De, "Extract all"), "Alle entpacken");
        assert_eq!(tr(Lang::En, "Extract all"), "Extract all");
        let mut keys: Vec<_> = German.iter().map(|(k, _)| *k).collect();
        keys.sort_unstable();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len());
    }

    #[test]
    fn german_shortcut_labels() {
        assert_eq!(shortcut_label("Ctrl+Shift+N", true), "Strg+Umschalt+N");
    }
}
