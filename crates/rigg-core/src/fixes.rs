//! Built-in game fix recipes, lossless `overrides.toml` application, and pure Lutris JSON parsing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

use crate::config::{GameConfig, Profile};
use crate::deps::TomlEditError;

include!(concat!(env!("OUT_DIR"), "/builtin_fixes.rs"));

/// A declarative game fix recipe (loaded from `fixes/<slug>.toml` or extracted from Lutris).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixRecipe {
    /// Human-readable display name.
    pub name: String,
    /// Optional Steam AppID.
    #[serde(default)]
    pub steam_app_id: Option<u64>,
    /// Optional `umu-protonfixes` GAMEID (e.g. `"umu-1245620"`).
    #[serde(default)]
    pub umu_id: Option<String>,
    /// Optional runner hint (e.g. `"native"`, `"ge"`).
    #[serde(default)]
    pub runner: Option<String>,
    /// Optional default launch arguments (e.g. `["--skip-launcher"]`).
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional `winetricks` verbs (e.g. `["vcrun2022"]`).
    #[serde(default)]
    pub deps: Vec<String>,
    /// Optional prefix-relative savegame paths (e.g. `["<appdata>/EldenRing"]`).
    #[serde(default)]
    pub saves: Vec<String>,
    /// Optional environment variables.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Human-readable notes explaining why these tweaks exist.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Upstream reference URLs (ProtonDB, Lutris, PCGamingWiki, `umu-protonfixes`).
    #[serde(default)]
    pub sources: Vec<String>,
}

impl FixRecipe {
    /// Converts this recipe into a [`GameConfig`] suitable for merging or Nix export.
    #[must_use]
    pub fn to_game_config(&self) -> GameConfig {
        GameConfig {
            steam_app_id: self.steam_app_id,
            umu_id: self.umu_id.clone(),
            runner: self.runner.clone(),
            args: (!self.args.is_empty()).then(|| self.args.clone()),
            saves: (!self.saves.is_empty()).then(|| self.saves.clone()),
            ludusavi_name: Some(self.name.clone()),
            overrides: Profile {
                deps: self.deps.clone(),
                env: self.env.clone(),
                ..Profile::default()
            },
            ..GameConfig::default()
        }
    }
}

/// A built-in fix recipe paired with its repository slug (filename stem).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinFix {
    /// Slug from `fixes/<slug>.toml`.
    pub slug: String,
    /// Parsed recipe.
    pub recipe: FixRecipe,
}

/// Returns all built-in committed recipes embedded from `fixes/*.toml`.
#[must_use]
pub fn builtin_fixes() -> Vec<BuiltinFix> {
    RAW_BUILTIN_FIXES
        .iter()
        .filter_map(|(slug, raw)| {
            toml::from_str::<FixRecipe>(raw)
                .ok()
                .map(|recipe| BuiltinFix {
                    slug: (*slug).to_owned(),
                    recipe,
                })
        })
        .collect()
}

/// Finds a built-in fix by slug (case-insensitive) or Steam AppID.
#[must_use]
pub fn find_builtin_fix(query: &str) -> Option<BuiltinFix> {
    let app_id = query.trim().parse::<u64>().ok();
    let query_lower = query.trim().to_ascii_lowercase();
    builtin_fixes().into_iter().find(|item| {
        item.slug.eq_ignore_ascii_case(&query_lower)
            || (app_id.is_some() && item.recipe.steam_app_id == app_id)
    })
}

/// Losslessly applies `recipe` under `[games.<game>]` in an `overrides.toml` document.
///
/// # Errors
///
/// Returns [`TomlEditError`] if `toml_src` is invalid TOML or has an incompatible structure.
pub fn apply_fix_toml(
    toml_src: &str,
    game: &str,
    recipe: &FixRecipe,
) -> Result<String, TomlEditError> {
    let mut doc: DocumentMut = toml_src.parse()?;

    let games_table = ensure_table_like(doc.as_table_mut(), "games", "games")?;
    let entry_table = ensure_table_like(games_table, game, &format!("games.{game}"))?;

    if let Some(app_id) = recipe.steam_app_id
        && let Ok(signed) = i64::try_from(app_id)
    {
        entry_table.insert("steam_app_id", Item::Value(Value::from(signed)));
    }
    if let Some(umu_id) = &recipe.umu_id {
        entry_table.insert("umu_id", Item::Value(Value::from(umu_id.as_str())));
    }
    if let Some(runner) = &recipe.runner {
        entry_table.insert("runner", Item::Value(Value::from(runner.as_str())));
    }
    if !recipe.name.trim().is_empty() {
        entry_table.insert(
            "ludusavi_name",
            Item::Value(Value::from(recipe.name.as_str())),
        );
    }
    if !recipe.args.is_empty() {
        let mut arr = Array::new();
        for arg in &recipe.args {
            arr.push(arg.as_str());
        }
        entry_table.insert("args", Item::Value(Value::Array(arr)));
    }
    if !recipe.deps.is_empty() {
        if !entry_table.contains_key("deps") {
            entry_table.insert("deps", Item::Value(Value::Array(Array::new())));
        }
        let Some(deps_array) = entry_table.get_mut("deps").and_then(Item::as_array_mut) else {
            return Err(TomlEditError::InvalidStructure {
                path: format!("games.{game}.deps"),
                expected: "an array",
            });
        };
        for verb in &recipe.deps {
            if !deps_array.iter().any(|v| v.as_str() == Some(verb.as_str())) {
                deps_array.push(verb.as_str());
            }
        }
    }
    if !recipe.saves.is_empty() {
        if !entry_table.contains_key("saves") {
            entry_table.insert("saves", Item::Value(Value::Array(Array::new())));
        }
        let Some(saves_array) = entry_table.get_mut("saves").and_then(Item::as_array_mut) else {
            return Err(TomlEditError::InvalidStructure {
                path: format!("games.{game}.saves"),
                expected: "an array",
            });
        };
        for path in &recipe.saves {
            if !saves_array
                .iter()
                .any(|v| v.as_str() == Some(path.as_str()))
            {
                saves_array.push(path.as_str());
            }
        }
    }
    if !recipe.env.is_empty() {
        let env_table = ensure_table_like(entry_table, "env", &format!("games.{game}.env"))?;
        for (key, value) in &recipe.env {
            env_table.insert(key, Item::Value(Value::from(value.as_str())));
        }
    }

    Ok(doc.to_string())
}

/// Summary of a Lutris game search result returned by `https://lutris.net/api/games?search=...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisGameHit {
    /// Lutris slug (e.g. `"elden-ring"`).
    pub slug: String,
    /// Display name.
    pub name: String,
    /// Optional Steam AppID if linked in Lutris.
    pub steam_app_id: Option<u64>,
}

/// Parses the JSON response from `https://lutris.net/api/games?search=...`.
///
/// # Errors
///
/// Returns [`serde_json::Error`] if the response is not valid JSON.
pub fn parse_lutris_search_json(json: &str) -> Result<Vec<LutrisGameHit>, serde_json::Error> {
    #[derive(Deserialize)]
    struct SearchResponse {
        #[serde(default)]
        results: Vec<SearchItem>,
    }
    #[derive(Deserialize)]
    struct SearchItem {
        slug: String,
        name: String,
        #[serde(default)]
        steamid: Option<u64>,
    }

    let parsed: SearchResponse = serde_json::from_str(json)?;
    Ok(parsed
        .results
        .into_iter()
        .map(|item| LutrisGameHit {
            slug: item.slug,
            name: item.name,
            steam_app_id: item.steamid.filter(|id| *id > 0),
        })
        .collect())
}

/// Extracts factual launch fixes (`deps`, `env`, `WINEDLLOVERRIDES`, `args`) from Lutris's
/// `https://lutris.net/api/installers/game/<slug>` JSON response.
///
/// # Errors
///
/// Returns [`serde_json::Error`] if the response is not valid JSON.
pub fn parse_lutris_installers_json(
    slug: &str,
    json: &str,
) -> Result<Vec<FixRecipe>, serde_json::Error> {
    let root: serde_json::Value = serde_json::from_str(json)?;
    let items = root
        .get("results")
        .and_then(serde_json::Value::as_array)
        .or_else(|| root.as_array())
        .cloned()
        .unwrap_or_default();

    let mut recipes = Vec::new();
    for item in items {
        let name = item
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(slug)
            .to_owned();
        let version = item
            .get("version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let steam_app_id = item
            .get("steamid")
            .and_then(serde_json::Value::as_u64)
            .filter(|id| *id > 0);
        let runner_raw = item
            .get("runner")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let runner = if runner_raw == "linux" {
            Some("native".to_owned())
        } else {
            None
        };

        let mut deps = Vec::new();
        let mut env = BTreeMap::new();
        let mut args = Vec::new();

        if let Some(script) = item.get("script") {
            extract_lutris_script(script, &mut deps, &mut env, &mut args);
        }

        let mut notes = Vec::new();
        if !version.is_empty() {
            notes.push(format!(
                "Extracted from Lutris installer variant: {version}"
            ));
        }
        if !runner_raw.is_empty() {
            notes.push(format!("Lutris runner: {runner_raw}"));
        }

        recipes.push(FixRecipe {
            name: if version.is_empty() {
                name
            } else {
                format!("{name} ({version})")
            },
            steam_app_id,
            umu_id: steam_app_id.map(|id| format!("umu-{id}")),
            runner,
            args,
            deps,
            saves: Vec::new(),
            env,
            notes,
            sources: vec![format!("https://lutris.net/games/{slug}/")],
        });
    }

    Ok(recipes)
}

fn extract_lutris_script(
    script: &serde_json::Value,
    deps: &mut Vec<String>,
    env: &mut BTreeMap<String, String>,
    args: &mut Vec<String>,
) {
    // 1. system.env
    if let Some(sys_env) = script
        .get("system")
        .and_then(|s| s.get("env"))
        .and_then(serde_json::Value::as_object)
    {
        for (key, val) in sys_env {
            if let Some(text) = json_scalar_to_string(val) {
                env.insert(key.clone(), text);
            }
        }
    }

    // 2. wine.overrides -> WINEDLLOVERRIDES
    if let Some(overrides) = script
        .get("wine")
        .and_then(|w| w.get("overrides"))
        .and_then(serde_json::Value::as_object)
    {
        let mut pairs = Vec::new();
        for (dll, mode) in overrides {
            if let Some(mode_str) = mode.as_str() {
                pairs.push(format!("{dll}={mode_str}"));
            }
        }
        if !pairs.is_empty() {
            env.insert("WINEDLLOVERRIDES".to_owned(), pairs.join(";"));
        }
    }

    // 3. game.args
    if let Some(raw_args) = script
        .get("game")
        .and_then(|g| g.get("args"))
        .and_then(serde_json::Value::as_str)
    {
        for token in raw_args.split_whitespace() {
            args.push(token.to_owned());
        }
    }

    // 4. installer steps: winetricks tasks
    if let Some(steps) = script
        .get("installer")
        .and_then(serde_json::Value::as_array)
    {
        for step in steps {
            if let Some(task) = step.get("task")
                && task.get("name").and_then(serde_json::Value::as_str) == Some("winetricks")
                && let Some(app_str) = task.get("app").and_then(serde_json::Value::as_str)
            {
                for verb in app_str.split_whitespace() {
                    let trimmed = verb.trim();
                    if !trimmed.is_empty()
                        && !trimmed.starts_with('-')
                        && !deps.iter().any(|existing| existing == trimmed)
                    {
                        deps.push(trimmed.to_owned());
                    }
                }
            }
        }
    }
}

fn json_scalar_to_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_owned()),
        serde_json::Value::Null | serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            None
        }
    }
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
    fn embeds_committed_fixes_and_finds_by_slug_or_app_id() {
        let fixes = builtin_fixes();
        assert_ne!(fixes.len(), 0);
        assert_eq!(
            find_builtin_fix("cs2").unwrap().recipe.steam_app_id,
            Some(730)
        );
        assert_eq!(find_builtin_fix("730").unwrap().slug, "cs2");
    }

    #[test]
    fn parses_lutris_installer_winetricks_env_and_overrides() {
        let json = r#"{
          "results": [{
            "name": "Skyrim SE",
            "version": "Steam",
            "runner": "wine",
            "steamid": 489830,
            "script": {
              "game": { "args": "--skip-launcher" },
              "system": { "env": { "PROTON_ENABLE_NVAPI": "1" } },
              "wine": { "overrides": { "xaudio2_7": "n,b" } },
              "installer": [
                { "task": { "name": "winetricks", "app": "vcrun2022 faudio" } }
              ]
            }
          }]
        }"#;

        let recipes = parse_lutris_installers_json("skyrim-se", json).unwrap();
        assert_eq!(recipes.len(), 1);
        let r = &recipes[0];
        assert_eq!(r.steam_app_id, Some(489_830));
        assert_eq!(r.deps, vec!["vcrun2022", "faudio"]);
        assert_eq!(r.args, vec!["--skip-launcher"]);
        assert_eq!(
            r.env.get("PROTON_ENABLE_NVAPI").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            r.env.get("WINEDLLOVERRIDES").map(String::as_str),
            Some("xaudio2_7=n,b")
        );
    }

    #[test]
    fn applies_fix_recipe_to_overrides_toml() {
        let fix = find_builtin_fix("cs2").unwrap();
        let updated = apply_fix_toml("# my overrides\n", "cs2", &fix.recipe).unwrap();
        assert!(updated.contains("# my overrides"));
        assert!(updated.contains("steam_app_id = 730"));
        assert!(updated.contains("runner = \"native\""));
        assert!(updated.contains("SDL_VIDEODRIVER = \"wayland\""));
    }
}
