//! A profile's own settings: `profile.toml` beside its database, holding the keys of
//! [`crate::shared_settings::SHARED`] and nothing else.
//!
//! The first profile keeps its keys in `config.toml` as today, so a one-person install has no
//! overlay. A second profile's keys are read over the config's: a key present in the overlay wins,
//! and a key absent from it is the device's.

use std::path::Path;

use crate::{
    config::{Config, Paths},
    settings::{self, SettingValue},
    shared_settings,
};

/// The config as `paths` holds it, with `overlay`'s shared keys read over it.
pub fn load_with_overlay(paths: &Paths, overlay: &Path) -> Result<Config, crate::Error> {
    let base = match std::fs::read_to_string(&paths.config_file) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(crate::Error::Config(format!(
                "cannot read {}: {e}",
                paths.config_file.display()
            )));
        }
    };
    let over = std::fs::read_to_string(overlay).unwrap_or_default();
    if over.trim().is_empty() {
        return Config::load(paths);
    }
    Config::from_toml(&merged(&base, &over)?)
}

/// `base` with the shared keys `over` sets written over it.
fn merged(base: &str, over: &str) -> Result<String, crate::Error> {
    let mut doc = base
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| crate::Error::Config(format!("config.toml is not valid TOML: {e}")))?;
    let over = over
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| crate::Error::Config(format!("profile.toml is not valid TOML: {e}")))?;
    for (table, key) in shared_settings::SHARED {
        let mut from = Some(over.as_table());
        for segment in *table {
            from = from.and_then(|t| t.get(segment)).and_then(|i| i.as_table());
        }
        let Some(item) = from.and_then(|t| t.get(key)) else { continue };
        let mut to = doc.as_table_mut();
        for segment in *table {
            to = to
                .entry(segment)
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_mut()
                .ok_or_else(|| crate::Error::Config(format!("{segment} is not a table")))?;
        }
        to.insert(key, item.clone());
    }
    // A profile's watch party name from before the room, kept in its overlay then: the room name
    // it has, unless it has set one since.
    let old = over
        .get(crate::config::LEGACY_SYNCPLAY_TABLE)
        .and_then(|t| t.get("name"))
        .filter(|_| over.get("room").and_then(|r| r.get("name")).is_none());
    if let Some(name) = old.and_then(|n| n.as_str()).map(str::trim).filter(|n| !n.is_empty()) {
        let room = doc
            .entry("room")
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_mut()
            .ok_or_else(|| crate::Error::Config("room is not a table".into()))?;
        room.insert("name", toml_edit::value(name));
    }
    Ok(doc.to_string())
}

/// Write a shared setting into a profile's overlay, never into the device's config. `false` when
/// the key is not shared, so the caller writes it to the config as it always did.
pub fn write_shared(
    overlay: &Path,
    table: &[&str],
    key: &str,
    value: SettingValue,
) -> Result<bool, crate::Error> {
    if !shared_settings::is_shared(table, key) {
        return Ok(false);
    }
    if let Some(dir) = overlay.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            crate::Error::Config(format!("cannot create {}: {e}", dir.display()))
        })?;
    }
    let as_paths = Paths {
        config_file: overlay.to_path_buf(),
        data_dir: overlay.parent().unwrap_or(overlay).to_path_buf(),
        cache_dir: overlay.parent().unwrap_or(overlay).to_path_buf(),
    };
    settings::write_key(&as_paths, table, key, value)?;
    Ok(true)
}

/// A profile's overlay as it is on disk, `None` when the profile never set a shared key. Deleting
/// the first profile removes the directory of the profile taking its place, this file with it, so
/// the caller reads it first and hands it to [`promote_text`] once the database has moved.
pub fn read_overlay(overlay: &Path) -> Result<Option<String>, crate::Error> {
    match std::fs::read_to_string(overlay) {
        Ok(src) => Ok(Some(src)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(crate::Error::Config(format!("cannot read {}: {e}", overlay.display()))),
    }
}

/// Write a profile's overlay, as [`read_overlay`] gave it, into `config.toml`: the profile takes
/// the first one's place. Its keys replace the config's, and a shared key it never set is left as
/// the config has it.
pub fn promote_text(paths: &Paths, over: &str) -> Result<(), crate::Error> {
    let base = std::fs::read_to_string(&paths.config_file).unwrap_or_default();
    let merged = merged(&base, over)?;
    Config::from_toml(&merged)?;
    if let Some(dir) = paths.config_file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&paths.config_file, merged)
        .map_err(|e| crate::Error::Config(format!("cannot write config.toml: {e}")))
}

/// Move a profile's overlay into `config.toml` and remove it, as [`promote_text`] does.
pub fn promote(paths: &Paths, overlay: &Path) -> Result<(), crate::Error> {
    let Some(over) = read_overlay(overlay)? else { return Ok(()) };
    promote_text(paths, &over)?;
    let _ = std::fs::remove_file(overlay);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kaeri-profile-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn paths(dir: &Path) -> Paths {
        Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("data"),
            cache_dir: dir.join("cache"),
        }
    }

    #[test]
    fn a_profiles_shared_keys_read_over_the_device_config_and_the_rest_stays() {
        let dir = scratch("overlay");
        let paths = paths(&dir);
        std::fs::write(&paths.config_file, "[playback]\nskip_opening = false\nquality = 720\n")
            .unwrap();
        let overlay = dir.join("profiles/p2/profile.toml");
        assert!(
            write_shared(&overlay, &["playback"], "skip_opening", SettingValue::Bool(true))
                .unwrap()
        );
        // Not shared: refused, so the caller writes the config.
        assert!(
            !write_shared(&overlay, &["playback"], "quality", SettingValue::Int(1080)).unwrap()
        );

        let config = load_with_overlay(&paths, &overlay).unwrap();
        assert!(config.playback.skip_opening, "the profile's own");
        assert_eq!(config.playback.quality, 720, "the device's");
        let plain = Config::load(&paths).unwrap();
        assert!(!plain.playback.skip_opening, "the config file itself is untouched");
    }

    #[test]
    fn a_profiles_old_watch_party_name_stays_its_own() {
        // From 0.5: the first profile's name in the config, the second's in its overlay.
        let dir = scratch("legacy-name");
        let paths = paths(&dir);
        std::fs::write(&paths.config_file, "[syncplay]\nname = \"Mika\"\n").unwrap();
        let overlay = dir.join("profiles/p2/profile.toml");
        std::fs::create_dir_all(overlay.parent().unwrap()).unwrap();
        std::fs::write(&overlay, "[syncplay]\nname = \"Aki\"\n").unwrap();
        assert_eq!(load_with_overlay(&paths, &overlay).unwrap().room.name, "Aki");
        assert_eq!(Config::load(&paths).unwrap().room.name, "Mika");
        // A room name of its own, written since, wins over the old one.
        write_shared(&overlay, &["room"], "name", SettingValue::Str("Aki R".into())).unwrap();
        assert_eq!(load_with_overlay(&paths, &overlay).unwrap().room.name, "Aki R");
        // Taking the first profile's place, it keeps its name.
        let dir2 = scratch("legacy-name-promote");
        let paths2 = super::tests::paths(&dir2);
        std::fs::write(&paths2.config_file, "[syncplay]\nname = \"Mika\"\n").unwrap();
        promote_text(&paths2, "[syncplay]\nname = \"Aki\"\n").unwrap();
        assert_eq!(Config::load(&paths2).unwrap().room.name, "Aki");
    }

    #[test]
    fn promotion_moves_the_overlay_into_the_config() {
        let dir = scratch("promote");
        let paths = paths(&dir);
        std::fs::write(&paths.config_file, "# mine\n[playback]\nquality = 720\n").unwrap();
        let overlay = dir.join("profiles/p2/profile.toml");
        write_shared(&overlay, &["playback"], "auto_next", SettingValue::Bool(false)).unwrap();
        promote(&paths, &overlay).unwrap();
        assert!(!overlay.exists());
        let text = std::fs::read_to_string(&paths.config_file).unwrap();
        assert!(text.contains("# mine") && text.contains("auto_next = false"), "{text}");
    }
}
