//! Pure savegame path expansion, external target layout, and `PRESSURE_VESSEL_FILESYSTEMS_RW` wiring.

use std::collections::BTreeMap;

/// A resolved savegame symlink mount between a Wine/Proton prefix path and an external save directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSaveMount {
    /// Original declared specification (e.g. `"<appdata>/EldenRing"`).
    pub spec: String,
    /// Absolute path inside the Wine/Proton prefix (symlink location).
    pub prefix_path: String,
    /// Absolute path outside the prefix under `saves_dir` (real storage directory).
    pub external_path: String,
}

/// Expands a declared save path spec against `wineprefix` into an absolute prefix path.
///
/// Supported placeholders:
/// - `<appdata>` -> `<prefix>/drive_c/users/steamuser/AppData/Roaming`
/// - `<localappdata>` -> `<prefix>/drive_c/users/steamuser/AppData/Local`
/// - `<locallow>` -> `<prefix>/drive_c/users/steamuser/AppData/LocalLow`
/// - `<documents>` -> `<prefix>/drive_c/users/steamuser/Documents`
/// - `<userprofile>` -> `<prefix>/drive_c/users/steamuser`
/// - `<public>` -> `<prefix>/drive_c/users/Public`
/// - `<prefix>` -> `<prefix>`
///
/// Relative paths without a placeholder resolve under `<prefix>/drive_c/users/steamuser/`.
#[must_use]
pub fn expand_save_prefix_path(wineprefix: &str, spec: &str) -> String {
    let pfx = wineprefix.trim_end_matches('/');
    let trimmed = spec.trim();

    let replacements = [
        (
            "<appdata>",
            format!("{pfx}/drive_c/users/steamuser/AppData/Roaming"),
        ),
        (
            "<localappdata>",
            format!("{pfx}/drive_c/users/steamuser/AppData/Local"),
        ),
        (
            "<locallow>",
            format!("{pfx}/drive_c/users/steamuser/AppData/LocalLow"),
        ),
        (
            "<documents>",
            format!("{pfx}/drive_c/users/steamuser/Documents"),
        ),
        ("<userprofile>", format!("{pfx}/drive_c/users/steamuser")),
        ("<public>", format!("{pfx}/drive_c/users/Public")),
        ("<prefix>", pfx.to_owned()),
    ];

    for (placeholder, base) in replacements {
        if let Some(rest) = trimmed.strip_prefix(placeholder) {
            let clean_rest = rest.trim_start_matches('/');
            return if clean_rest.is_empty() {
                base
            } else {
                format!("{base}/{clean_rest}")
            };
        }
    }

    if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!(
            "{pfx}/drive_c/users/steamuser/{}",
            trimmed.trim_start_matches('/')
        )
    }
}

/// Sanitizes a game name into a safe, deterministic directory slug under `saves_dir`.
#[must_use]
pub fn sanitize_save_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "game".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Resolves all declared `specs` into [`PlannedSaveMount`] entries under `<saves_dir>/<slug>/`.
#[must_use]
pub fn plan_save_mounts(
    saves_dir: &str,
    game_name: &str,
    wineprefix: &str,
    specs: &[String],
) -> Vec<PlannedSaveMount> {
    let base = saves_dir.trim_end_matches('/');
    let slug = sanitize_save_slug(game_name);
    let mut mounts = Vec::with_capacity(specs.len());

    for (idx, spec) in specs.iter().enumerate() {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            continue;
        }
        let prefix_path = expand_save_prefix_path(wineprefix, trimmed);
        let leaf = sanitize_slot_leaf(trimmed);
        let external_path = format!("{base}/{slug}/{idx}-{leaf}");
        mounts.push(PlannedSaveMount {
            spec: trimmed.to_owned(),
            prefix_path,
            external_path,
        });
    }

    mounts
}

/// Appends `dir` to `PRESSURE_VESSEL_FILESYSTEMS_RW` in `env` (colon-separated, deduplicated)
/// so Steam's `pressure-vessel` / `umu-run` container can read and write external save directories.
pub fn append_pressure_vessel_rw(env: &mut BTreeMap<String, String>, dir: &str) -> String {
    let clean = dir.trim_end_matches('/');
    if clean.is_empty() {
        return env
            .get("PRESSURE_VESSEL_FILESYSTEMS_RW")
            .cloned()
            .unwrap_or_default();
    }

    let mut entries: Vec<String> =
        env.get("PRESSURE_VESSEL_FILESYSTEMS_RW")
            .map_or_default(|existing| {
                existing
                    .split(':')
                    .filter(|part| !part.is_empty())
                    .map(ToOwned::to_owned)
                    .collect()
            });

    if !entries.iter().any(|existing| existing == clean) {
        entries.push(clean.to_owned());
    }

    let joined = entries.join(":");
    env.insert("PRESSURE_VESSEL_FILESYSTEMS_RW".to_owned(), joined.clone());
    joined
}

/// Checks whether a save path spec contains parent-directory traversal (`..`).
#[must_use]
pub fn has_path_traversal(spec: &str) -> bool {
    spec.split(['/', '\\']).any(|seg| seg == "..")
}

fn sanitize_slot_leaf(spec: &str) -> String {
    let leaf = spec
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("save");
    let mut out = String::with_capacity(leaf.len());
    for ch in leaf.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "save".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_and_plans_mounts() {
        let mounts = plan_save_mounts(
            "/var/games/saves/",
            "elden-ring",
            "/steam/compatdata/1245620/pfx",
            &[
                "<appdata>/EldenRing".into(),
                "<documents>/My Games/Skyrim Special Edition".into(),
            ],
        );

        assert_eq!(mounts.len(), 2);
        assert_eq!(
            mounts[0].prefix_path,
            "/steam/compatdata/1245620/pfx/drive_c/users/steamuser/AppData/Roaming/EldenRing"
        );
        assert_eq!(
            mounts[0].external_path,
            "/var/games/saves/elden-ring/0-eldenring"
        );
        assert_eq!(
            mounts[1].prefix_path,
            "/steam/compatdata/1245620/pfx/drive_c/users/steamuser/Documents/My Games/Skyrim Special Edition"
        );
        assert_eq!(
            mounts[1].external_path,
            "/var/games/saves/elden-ring/1-skyrim-special-edition"
        );
    }

    #[test]
    fn appends_pressure_vessel_rw_without_duplicates() {
        let mut env =
            BTreeMap::from([("PRESSURE_VESSEL_FILESYSTEMS_RW".into(), "/mnt/mods".into())]);
        let val = append_pressure_vessel_rw(&mut env, "/var/games/saves/");
        assert_eq!(val, "/mnt/mods:/var/games/saves");
        let val2 = append_pressure_vessel_rw(&mut env, "/var/games/saves");
        assert_eq!(val2, "/mnt/mods:/var/games/saves");
    }
}
