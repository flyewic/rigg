//! On-demand Lutris API lookup and atomic `overrides.toml` fix application.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use rigg_core::{
    FixRecipe, LutrisGameHit, apply_fix_toml, parse_lutris_installers_json,
    parse_lutris_search_json,
};

use crate::EngineError;
use crate::deps::write_atomic;

const LUTRIS_SEARCH_URL: &str = "https://lutris.net/api/games";
const LUTRIS_INSTALLERS_URL: &str = "https://lutris.net/api/installers/game";

/// Losslessly and atomically applies `recipe` under `[games.<game>]` in `overrides_path`.
///
/// # Errors
///
/// Returns [`EngineError`] if reading, editing, or writing `overrides_path` fails.
pub fn apply_fix_to_overrides(
    overrides_path: &Path,
    game: &str,
    recipe: &FixRecipe,
) -> Result<(), EngineError> {
    let existing = match fs::read_to_string(overrides_path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(EngineError::ReadConfig {
                path: overrides_path.to_path_buf(),
                source,
            });
        }
    };

    let updated =
        apply_fix_toml(&existing, game, recipe).map_err(|source| EngineError::EditOverrides {
            path: overrides_path.to_path_buf(),
            source,
        })?;

    write_atomic(overrides_path, updated.as_bytes())
}

/// Searches Lutris's public API for games matching `query`.
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if the HTTP request or JSON parsing fails.
pub fn search_lutris_games(query: &str) -> Result<Vec<LutrisGameHit>, EngineError> {
    let agent = build_http_agent();
    let mut response = agent
        .get(LUTRIS_SEARCH_URL)
        .query("search", query)
        .header("User-Agent", user_agent())
        .call()
        .map_err(|err| EngineError::ToolFailed {
            tool: "lutris-api".to_owned(),
            detail: err.to_string(),
        })?;

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| EngineError::ToolFailed {
            tool: "lutris-api".to_owned(),
            detail: err.to_string(),
        })?;

    parse_lutris_search_json(&body).map_err(|err| EngineError::ToolFailed {
        tool: "lutris-api".to_owned(),
        detail: format!("failed to parse search response: {err}"),
    })
}

/// Fetches installer recipes for a Lutris game `slug` and extracts factual launch fixes.
///
/// # Errors
///
/// Returns [`EngineError::ToolFailed`] if the HTTP request or JSON parsing fails.
pub fn fetch_lutris_installers(slug: &str) -> Result<Vec<FixRecipe>, EngineError> {
    let agent = build_http_agent();
    let url = format!("{LUTRIS_INSTALLERS_URL}/{slug}");
    let mut response = agent
        .get(&url)
        .header("User-Agent", user_agent())
        .call()
        .map_err(|err| EngineError::ToolFailed {
            tool: "lutris-api".to_owned(),
            detail: err.to_string(),
        })?;

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| EngineError::ToolFailed {
            tool: "lutris-api".to_owned(),
            detail: err.to_string(),
        })?;

    parse_lutris_installers_json(slug, &body).map_err(|err| EngineError::ToolFailed {
        tool: "lutris-api".to_owned(),
        detail: format!("failed to parse installers response: {err}"),
    })
}

fn build_http_agent() -> ureq::Agent {
    #[expect(
        deprecated,
        reason = "ring avoids cmake/aws-lc-sys build dependency in Nix"
    )]
    drop(rustls::crypto::ring::default_provider().install_default());
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(12)))
        .build();
    config.into()
}

fn user_agent() -> String {
    format!("rigg/{}", env!("CARGO_PKG_VERSION"))
}
