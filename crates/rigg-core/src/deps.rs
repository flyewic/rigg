//! Curated winetricks dependency catalog and lossless `overrides.toml` editing.

use thiserror::Error;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

/// A curated winetricks verb entry shown in `rigg deps` / `fzf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepEntry {
    /// Winetricks verb name (e.g. `"vcrun2022"`).
    pub verb: &'static str,
    /// Category label (e.g. `"runtime"`, `"directx"`, `"fonts"`, `"media"`, `"tweaks"`).
    pub category: &'static str,
    /// Short human-readable description.
    pub description: &'static str,
}

/// Curated catalog of common Linux/Proton gaming winetricks dependencies.
pub const CURATED_DEPS: &[DepEntry] = &[
    // C++ / .NET / Runtimes
    DepEntry {
        verb: "vcrun2022",
        category: "runtime",
        description: "Visual C++ 2015-2022 redistributable (most modern games)",
    },
    DepEntry {
        verb: "vcrun2019",
        category: "runtime",
        description: "Visual C++ 2015-2019 redistributable",
    },
    DepEntry {
        verb: "vcrun2013",
        category: "runtime",
        description: "Visual C++ 2013 redistributable",
    },
    DepEntry {
        verb: "vcrun2012",
        category: "runtime",
        description: "Visual C++ 2012 redistributable",
    },
    DepEntry {
        verb: "vcrun2010",
        category: "runtime",
        description: "Visual C++ 2010 redistributable",
    },
    DepEntry {
        verb: "vcrun2008",
        category: "runtime",
        description: "Visual C++ 2008 redistributable",
    },
    DepEntry {
        verb: "dotnet48",
        category: "runtime",
        description: ".NET Framework 4.8 (mod managers, older launchers)",
    },
    DepEntry {
        verb: "dotnetdesktop6",
        category: "runtime",
        description: ".NET 6 Desktop Runtime",
    },
    DepEntry {
        verb: "dotnetdesktop8",
        category: "runtime",
        description: ".NET 8 Desktop Runtime",
    },
    DepEntry {
        verb: "physx",
        category: "runtime",
        description: "NVIDIA PhysX legacy runtime",
    },
    DepEntry {
        verb: "xna40",
        category: "runtime",
        description: "Microsoft XNA Framework 4.0",
    },
    DepEntry {
        verb: "openal",
        category: "runtime",
        description: "OpenAL audio runtime",
    },
    // DirectX / Graphics
    DepEntry {
        verb: "d3dcompiler_47",
        category: "directx",
        description: "Direct3D HLSL shader compiler 47",
    },
    DepEntry {
        verb: "d3dcompiler_43",
        category: "directx",
        description: "Direct3D HLSL shader compiler 43",
    },
    DepEntry {
        verb: "d3dx9",
        category: "directx",
        description: "DirectX 9 extensions (d3dx9_24..43)",
    },
    DepEntry {
        verb: "d3dx10",
        category: "directx",
        description: "DirectX 10 extensions",
    },
    DepEntry {
        verb: "d3dx11_43",
        category: "directx",
        description: "DirectX 11 extensions",
    },
    DepEntry {
        verb: "dxvk",
        category: "directx",
        description: "DXVK Vulkan translation layer for D3D8/9/10/11",
    },
    DepEntry {
        verb: "vkd3d",
        category: "directx",
        description: "VKD3D-Proton Vulkan translation layer for D3D12",
    },
    // Audio / Media codecs
    DepEntry {
        verb: "faudio",
        category: "media",
        description: "FAudio XAudio2 reimplementation",
    },
    DepEntry {
        verb: "xact",
        category: "media",
        description: "Microsoft XACT audio engine",
    },
    DepEntry {
        verb: "mf",
        category: "media",
        description: "Windows Media Foundation (cutscenes/video playback)",
    },
    DepEntry {
        verb: "quartz",
        category: "media",
        description: "DirectShow runtime (older in-game videos)",
    },
    DepEntry {
        verb: "lavfilters",
        category: "media",
        description: "LAV DirectShow audio/video codecs",
    },
    // Fonts
    DepEntry {
        verb: "corefonts",
        category: "fonts",
        description: "MS Core Fonts (Arial, Times, Courier, Verdana)",
    },
    DepEntry {
        verb: "allfonts",
        category: "fonts",
        description: "All standard Windows font packages",
    },
    DepEntry {
        verb: "cjkfonts",
        category: "fonts",
        description: "Chinese/Japanese/Korean fonts (fixes missing glyphs)",
    },
    DepEntry {
        verb: "tahoma",
        category: "fonts",
        description: "MS Tahoma font (common in launchers/installers)",
    },
    // Prefix tweaks
    DepEntry {
        verb: "win10",
        category: "tweaks",
        description: "Set Wine Windows version to Windows 10",
    },
    DepEntry {
        verb: "win11",
        category: "tweaks",
        description: "Set Wine Windows version to Windows 11",
    },
    DepEntry {
        verb: "sandbox",
        category: "tweaks",
        description: "Isolate prefix from host home directories",
    },
];

/// Errors returned while editing an `overrides.toml` document.
#[derive(Debug, Error)]
pub enum TomlEditError {
    /// Existing TOML file could not be parsed.
    #[error("failed to parse TOML document: {0}")]
    Parse(#[from] toml_edit::TomlError),
    /// Target TOML key has an unexpected value type.
    #[error("invalid TOML structure at `{path}`: expected {expected}")]
    InvalidStructure {
        /// Dotted TOML key path.
        path: String,
        /// Expected TOML type (e.g. `"a table"`, `"an array"`).
        expected: &'static str,
    },
}

/// Formats a [`DepEntry`] into a tab-separated line suitable for `fzf`.
#[must_use]
pub fn format_fzf_line(entry: &DepEntry, installed_marker: &str) -> String {
    format!(
        "{}\t[{}]{}\t{}",
        entry.verb, entry.category, installed_marker, entry.description
    )
}

/// Extracts the verb name from a line returned by `fzf` (first whitespace/tab-delimited token).
#[must_use]
pub fn parse_fzf_verb(line: &str) -> Option<&str> {
    let verb = line.split_whitespace().next()?;
    if verb.is_empty() { None } else { Some(verb) }
}

/// Losslessly adds `verbs` to `[games.<game>].deps` in a TOML document.
///
/// Returns `(updated_toml, newly_added_verbs)`.
///
/// # Errors
///
/// Returns [`TomlEditError`] if `toml_src` is invalid TOML or has a non-table/non-array at `games.<game>.deps`.
pub fn add_game_deps_toml(
    toml_src: &str,
    game: &str,
    verbs: &[String],
) -> Result<(String, Vec<String>), TomlEditError> {
    let cleaned: Vec<&str> = verbs
        .iter()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Ok((toml_src.to_owned(), Vec::new()));
    }

    let mut doc: DocumentMut = toml_src.parse()?;

    let games_table = ensure_table_like(doc.as_table_mut(), "games", "games")?;
    let entry_table = ensure_table_like(games_table, game, &format!("games.{game}"))?;

    if !entry_table.contains_key("deps") {
        entry_table.insert("deps", Item::Value(Value::Array(Array::new())));
    }
    let Some(deps_array) = entry_table.get_mut("deps").and_then(Item::as_array_mut) else {
        return Err(TomlEditError::InvalidStructure {
            path: format!("games.{game}.deps"),
            expected: "an array",
        });
    };

    let mut added = Vec::new();
    for verb in cleaned {
        let already_present = deps_array.iter().any(|val| val.as_str() == Some(verb));
        if !already_present {
            deps_array.push(verb);
            added.push(verb.to_owned());
        }
    }

    Ok((doc.to_string(), added))
}

/// Losslessly removes `verbs` from `[games.<game>].deps` in a TOML document.
///
/// Returns `(updated_toml, removed_verbs)`.
///
/// # Errors
///
/// Returns [`TomlEditError`] if `toml_src` is invalid TOML or has a non-array at `games.<game>.deps`.
pub fn remove_game_deps_toml(
    toml_src: &str,
    game: &str,
    verbs: &[String],
) -> Result<(String, Vec<String>), TomlEditError> {
    let mut doc: DocumentMut = toml_src.parse()?;

    let Some(games_item) = doc.get_mut("games") else {
        return Ok((doc.to_string(), Vec::new()));
    };
    let Some(games_table) = games_item.as_table_like_mut() else {
        return Err(TomlEditError::InvalidStructure {
            path: "games".to_owned(),
            expected: "a table",
        });
    };
    let Some(game_item) = games_table.get_mut(game) else {
        return Ok((doc.to_string(), Vec::new()));
    };
    let Some(entry_table) = game_item.as_table_like_mut() else {
        return Err(TomlEditError::InvalidStructure {
            path: format!("games.{game}"),
            expected: "a table",
        });
    };
    let Some(deps_item) = entry_table.get_mut("deps") else {
        return Ok((doc.to_string(), Vec::new()));
    };
    let Some(deps_array) = deps_item.as_array_mut() else {
        return Err(TomlEditError::InvalidStructure {
            path: format!("games.{game}.deps"),
            expected: "an array",
        });
    };

    let mut removed = Vec::new();
    deps_array.retain(|val| {
        if let Some(existing) = val.as_str()
            && verbs.iter().any(|v| v.trim() == existing)
        {
            removed.push(existing.to_owned());
            return false;
        }
        true
    });

    Ok((doc.to_string(), removed))
}

fn ensure_table_like<'a>(
    parent: &'a mut dyn TableLike,
    key: &str,
    full_path: &str,
) -> Result<&'a mut dyn TableLike, TomlEditError> {
    if !parent.contains_key(key) {
        let mut table = Table::new();
        table.set_implicit(key == "games");
        parent.insert(key, Item::Table(table));
    }
    parent
        .get_mut(key)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| TomlEditError::InvalidStructure {
            path: full_path.to_owned(),
            expected: "a table",
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removes_deps_preserving_comments_and_inline_tables() {
        let initial = "# local overrides\n[games]\ncyberpunk = { runner = \"ge\" }\n";
        let (updated, added) = add_game_deps_toml(
            initial,
            "cyberpunk",
            &["vcrun2022".into(), "corefonts".into(), "vcrun2022".into()],
        )
        .unwrap();

        assert_eq!(added, vec!["vcrun2022", "corefonts"]);
        assert!(updated.contains("# local overrides"));
        assert!(updated.contains("vcrun2022"));
        assert!(updated.contains("corefonts"));

        let (after_rm, removed) =
            remove_game_deps_toml(&updated, "cyberpunk", &["corefonts".into()]).unwrap();
        assert_eq!(removed, vec!["corefonts"]);
        assert!(after_rm.contains("vcrun2022"));
        assert!(!after_rm.contains("corefonts"));
    }

    #[test]
    fn empty_verbs_does_not_mutate_toml() {
        let initial = "# untouched\n";
        let (updated, added) = add_game_deps_toml(initial, "skyrim", &[]).unwrap();
        assert_eq!(updated, initial);
        assert_eq!(added, Vec::<String>::new());
    }

    #[test]
    fn parses_fzf_selection_line() {
        let line = format_fzf_line(&CURATED_DEPS[0], " *");
        assert_eq!(parse_fzf_verb(&line), Some("vcrun2022"));
    }
}
