//! Validates all committed game fix recipes under `fixes/*.toml`.
#![expect(clippy::print_stdout, reason = "CLI output")]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixRecipe {
    name: String,
    #[serde(default)]
    steam_app_id: Option<u64>,
    #[serde(default)]
    umu_id: Option<String>,
    #[serde(default)]
    runner: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    deps: Vec<String>,
    #[serde(default)]
    saves: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    notes: Vec<String>,
    sources: Vec<String>,
}

pub(crate) fn run() -> Result<()> {
    let dir = Path::new("fixes");
    if !dir.is_dir() {
        println!("xtask fixes: no fixes/ directory found");
        return Ok(());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).context("failed to read fixes/ directory")? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            entries.push(path);
        }
    }
    entries.sort();

    let mut seen_steam_ids: BTreeMap<u64, String> = BTreeMap::new();
    let mut violations = Vec::new();

    for path in &entries {
        let label = path.display().to_string();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem.is_empty()
            || !stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            violations.push(format!(
                "{label}: filename stem must be lowercase kebab-case"
            ));
        }

        let contents =
            fs::read_to_string(path).with_context(|| format!("failed to read `{label}`"))?;
        let recipe: FixRecipe = match toml::from_str(&contents) {
            Ok(parsed) => parsed,
            Err(err) => {
                violations.push(format!("{label}: invalid TOML: {err}"));
                continue;
            }
        };

        if recipe.name.trim().is_empty() {
            violations.push(format!("{label}: `name` must not be empty"));
        }
        if recipe.sources.is_empty() {
            violations.push(format!("{label}: `sources` must contain at least one URL"));
        }
        for url in &recipe.sources {
            if !url.starts_with("https://") {
                violations.push(format!("{label}: source `{url}` must start with https://"));
            }
        }
        if let Some(app_id) = recipe.steam_app_id {
            if app_id == 0 {
                violations.push(format!("{label}: `steam_app_id` must be greater than zero"));
            } else if let Some(first) = seen_steam_ids.get(&app_id) {
                violations.push(format!(
                    "{label}: duplicate steam_app_id {app_id} (already in {first})"
                ));
            } else {
                seen_steam_ids.insert(app_id, label.clone());
            }
        }
        if let Some(umu_id) = &recipe.umu_id
            && umu_id.trim().is_empty()
        {
            violations.push(format!("{label}: `umu_id` must not be empty"));
        }
        if let Some(runner) = &recipe.runner
            && runner.trim().is_empty()
        {
            violations.push(format!("{label}: `runner` must not be empty"));
        }
        for key in recipe.env.keys() {
            if key.is_empty() || key.contains('=') || key.contains('\0') {
                violations.push(format!("{label}: invalid env key `{key}`"));
            }
        }
        for save_path in &recipe.saves {
            if save_path.trim().is_empty() || save_path.split(['/', '\\']).any(|seg| seg == "..") {
                violations.push(format!("{label}: invalid save path `{save_path}`"));
            }
        }
        // Touch optional fields so dead_code never warns.
        let _ = (&recipe.args, &recipe.deps, &recipe.notes);
    }

    if !violations.is_empty() {
        bail!(
            "fixes/ validation failed:\n  - {}",
            violations.join("\n  - ")
        );
    }

    println!("xtask fixes: verified {} game fix recipe(s)", entries.len());
    Ok(())
}
