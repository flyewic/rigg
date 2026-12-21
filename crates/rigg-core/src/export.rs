//! Pure Nix attrset exporter for `rigg export-nix`.

use std::collections::BTreeMap;

use crate::config::{Config, DisplayConfig, GameConfig, GamescopeConfig, Profile};

/// Formats a [`Config`] (typically loaded from `overrides.toml`) as a Nix
/// `programs.rigg = { ... };` snippet.
#[must_use]
pub fn export_config_nix(config: &Config) -> String {
    let mut lines = vec!["programs.rigg = {".to_owned()];

    if !is_display_empty(&config.display) {
        push_display(&mut lines, &config.display, 2);
    }

    if !config.default_profiles.is_empty() {
        let items = format_str_list(&config.default_profiles);
        lines.push(format!("  defaultProfiles = {items};"));
    }

    if let Some(runner) = &config.default_runner {
        lines.push(format!("  defaultRunner = {};", nix_string(runner)));
    }

    if !config.profiles.is_empty() {
        lines.push("  profiles = {".to_owned());
        for (name, profile) in &config.profiles {
            let key = nix_attr_key(name);
            lines.push(format!("    {key} = {{"));
            push_profile_fields(&mut lines, profile, 6);
            lines.push("    };".to_owned());
        }
        lines.push("  };".to_owned());
    }

    if !config.games.is_empty() {
        lines.push("  games = {".to_owned());
        for (name, game) in &config.games {
            let key = nix_attr_key(name);
            lines.push(format!("    {key} = {{"));
            push_game_fields(&mut lines, game, 6);
            lines.push("    };".to_owned());
        }
        lines.push("  };".to_owned());
    }

    lines.push("};".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

/// Formats a single [`GameConfig`] as a Nix `programs.rigg.games.<name> = { ... };` snippet.
#[must_use]
pub fn export_game_nix(name: &str, game: &GameConfig) -> String {
    let key = nix_attr_key(name);
    let mut lines = vec![format!("programs.rigg.games.{key} = {{")];
    push_game_fields(&mut lines, game, 2);
    lines.push("};".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

fn is_display_empty(display: &DisplayConfig) -> bool {
    display.width.is_none()
        && display.height.is_none()
        && display.refresh.is_none()
        && display.hdr.is_none()
}

fn push_display(lines: &mut Vec<String>, display: &DisplayConfig, indent: usize) {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    lines.push(format!("{pad}display = {{"));
    if let Some(width) = display.width {
        lines.push(format!("{inner}width = {width};"));
    }
    if let Some(height) = display.height {
        lines.push(format!("{inner}height = {height};"));
    }
    if let Some(refresh) = display.refresh {
        lines.push(format!("{inner}refresh = {refresh};"));
    }
    if let Some(hdr) = display.hdr {
        lines.push(format!("{inner}hdr = {hdr};"));
    }
    lines.push(format!("{pad}}};"));
}

fn push_game_fields(lines: &mut Vec<String>, game: &GameConfig, indent: usize) {
    let pad = " ".repeat(indent);
    if let Some(app_id) = game.steam_app_id {
        lines.push(format!("{pad}steamAppId = {app_id};"));
    }
    if let Some(match_exe) = &game.match_exe {
        lines.push(format!("{pad}matchExe = {};", nix_string(match_exe)));
    }
    if let Some(exe) = &game.exe {
        lines.push(format!("{pad}exe = {};", nix_string(exe)));
    }
    if !game.args.is_empty() {
        lines.push(format!("{pad}args = {};", format_str_list(&game.args)));
    }
    if let Some(working_dir) = &game.working_dir {
        lines.push(format!("{pad}workingDir = {};", nix_string(working_dir)));
    }
    if let Some(runner) = &game.runner {
        lines.push(format!("{pad}runner = {};", nix_string(runner)));
    }
    if let Some(prefix) = &game.prefix {
        lines.push(format!("{pad}prefix = {};", nix_string(prefix)));
    }
    if let Some(umu_id) = &game.umu_id {
        lines.push(format!("{pad}umuId = {};", nix_string(umu_id)));
    }
    if !game.profiles.is_empty() {
        lines.push(format!(
            "{pad}profiles = {};",
            format_str_list(&game.profiles)
        ));
    }
    if !game.companions.is_empty() {
        lines.push(format!("{pad}companions = {{"));
        let entry_pad = " ".repeat(indent + 2);
        let field_pad = " ".repeat(indent + 4);
        for (name, companion) in &game.companions {
            let key = nix_attr_key(name);
            lines.push(format!("{entry_pad}{key} = {{"));
            lines.push(format!("{field_pad}exe = {};", nix_string(&companion.exe)));
            if !companion.args.is_empty() {
                lines.push(format!(
                    "{field_pad}args = {};",
                    format_str_list(&companion.args)
                ));
            }
            if let Some(dir) = &companion.working_dir {
                lines.push(format!("{field_pad}workingDir = {};", nix_string(dir)));
            }
            if !companion.auto_start {
                lines.push(format!("{field_pad}autoStart = false;"));
            }
            if let Some(in_prefix) = companion.in_prefix {
                lines.push(format!("{field_pad}inPrefix = {in_prefix};"));
            }
            if companion.delay_ms > 0 {
                lines.push(format!("{field_pad}delayMs = {};", companion.delay_ms));
            }
            if !companion.kill_on_exit {
                lines.push(format!("{field_pad}killOnExit = false;"));
            }
            if !companion.env.is_empty() {
                push_env_map(lines, &companion.env, indent + 4);
            }
            lines.push(format!("{entry_pad}}};"));
        }
        lines.push(format!("{pad}}};"));
    }
    push_profile_fields(lines, &game.overrides, indent);
}

fn push_profile_fields(lines: &mut Vec<String>, profile: &Profile, indent: usize) {
    let pad = " ".repeat(indent);
    if let Some(val) = profile.systemd_scope {
        lines.push(format!("{pad}systemdScope = {val};"));
    }
    if let Some(val) = profile.gamemode {
        lines.push(format!("{pad}gamemode = {val};"));
    }
    if let Some(val) = profile.mangohud {
        lines.push(format!("{pad}mangohud = {val};"));
    }
    if let Some(cfg) = &profile.mangohud_config {
        lines.push(format!("{pad}mangohudConfig = {};", nix_string(cfg)));
    }
    if let Some(gs) = &profile.gamescope {
        push_gamescope(lines, gs, indent);
    }
    if !profile.env.is_empty() {
        push_env_map(lines, &profile.env, indent);
    }
    if !profile.unset_env.is_empty() {
        lines.push(format!(
            "{pad}unsetEnv = {};",
            format_str_list(&profile.unset_env)
        ));
    }
    if !profile.deps.is_empty() {
        lines.push(format!("{pad}deps = {};", format_str_list(&profile.deps)));
    }
    if !profile.pre_hooks.is_empty() {
        lines.push(format!(
            "{pad}preHooks = {};",
            format_str_list(&profile.pre_hooks)
        ));
    }
    if !profile.post_hooks.is_empty() {
        lines.push(format!(
            "{pad}postHooks = {};",
            format_str_list(&profile.post_hooks)
        ));
    }
}

fn push_gamescope(lines: &mut Vec<String>, gs: &GamescopeConfig, indent: usize) {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    lines.push(format!("{pad}gamescope = {{"));
    if let Some(val) = gs.enabled {
        lines.push(format!("{inner}enabled = {val};"));
    }
    if let Some(val) = gs.width {
        lines.push(format!("{inner}width = {val};"));
    }
    if let Some(val) = gs.height {
        lines.push(format!("{inner}height = {val};"));
    }
    if let Some(val) = gs.refresh {
        lines.push(format!("{inner}refresh = {val};"));
    }
    if let Some(val) = gs.fullscreen {
        lines.push(format!("{inner}fullscreen = {val};"));
    }
    if let Some(val) = gs.hdr {
        lines.push(format!("{inner}hdr = {val};"));
    }
    if !gs.extra_args.is_empty() {
        lines.push(format!(
            "{inner}extraArgs = {};",
            format_str_list(&gs.extra_args)
        ));
    }
    lines.push(format!("{pad}}};"));
}

fn push_env_map(lines: &mut Vec<String>, env: &BTreeMap<String, String>, indent: usize) {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    lines.push(format!("{pad}env = {{"));
    for (key, value) in env {
        lines.push(format!(
            "{inner}{} = {};",
            nix_attr_key(key),
            nix_string(value)
        ));
    }
    lines.push(format!("{pad}}};"));
}

fn format_str_list(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|item| nix_string(item)).collect();
    format!("[ {} ]", parts.join(" "))
}

fn nix_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '$' => out.push_str("\\$"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn nix_attr_key(key: &str) -> String {
    let mut chars = key.chars();
    let valid_start = chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_');
    let valid_rest = chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '\''));
    if valid_start && valid_rest {
        key.to_owned()
    } else {
        nix_string(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_game_with_camel_case_nix_options() {
        let game = GameConfig {
            exe: Some("/var/games/elden/game.exe".into()),
            runner: Some("ge".into()),
            umu_id: Some("umu-1245620".into()),
            profiles: vec!["hdr".into()],
            overrides: Profile {
                env: BTreeMap::from([("PROTON_ENABLE_NVAPI".into(), "1".into())]),
                gamemode: Some(true),
                ..Profile::default()
            },
            ..GameConfig::default()
        };

        let nix = export_game_nix("elden-ring", &game);
        assert!(nix.contains("programs.rigg.games.elden-ring = {"));
        assert!(nix.contains("exe = \"/var/games/elden/game.exe\";"));
        assert!(nix.contains("runner = \"ge\";"));
        assert!(nix.contains("umuId = \"umu-1245620\";"));
        assert!(nix.contains("profiles = [ \"hdr\" ];"));
        assert!(nix.contains("gamemode = true;"));
        assert!(nix.contains("PROTON_ENABLE_NVAPI = \"1\";"));
    }
}
