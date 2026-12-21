//! Pure Nix attrset exporter for `rigg export-nix`.

use std::collections::BTreeMap;

use crate::config::{Config, DisplayConfig, GameConfig, GamescopeConfig, Profile};

const NIX_KEYWORDS: &[&str] = &[
    "assert", "else", "if", "in", "inherit", "let", "or", "rec", "then", "with",
];

/// Formats a [`Config`] (typically loaded from `overrides.toml`) as a Nix
/// `programs.rigg = { ... };` snippet.
#[must_use]
pub fn export_config_nix(config: &Config) -> String {
    let mut lines = vec!["programs.rigg = {".to_owned()];

    if !is_display_empty(&config.display) {
        push_display(&mut lines, &config.display, 2);
    }

    if let Some(defaults) = &config.default_profiles {
        let items = format_str_list(defaults);
        lines.push(format!("  defaultProfiles = {items};"));
    }

    if let Some(runner) = &config.default_runner {
        lines.push(format!("  defaultRunner = {};", nix_string(runner)));
    }

    if let Some(saves_dir) = &config.saves_dir {
        lines.push(format!("  savesDir = {};", nix_string(saves_dir)));
    }

    if !config.runners.is_empty() {
        lines.push("  runners = {".to_owned());
        for (name, runner) in &config.runners {
            let key = nix_attr_key(name);
            lines.push(format!("    {key} = {{"));
            if !runner.path.is_empty() {
                lines.push(format!("      path = {};", nix_string(&runner.path)));
            }
            if let Some(desc) = &runner.description {
                lines.push(format!("      description = {};", nix_string(desc)));
            }
            lines.push("    };".to_owned());
        }
        lines.push("  };".to_owned());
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

fn is_gamescope_empty(gs: &GamescopeConfig) -> bool {
    gs.enabled.is_none()
        && gs.width.is_none()
        && gs.height.is_none()
        && gs.refresh.is_none()
        && gs.fullscreen.is_none()
        && gs.hdr.is_none()
        && gs.extra_args.is_empty()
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
    if let Some(args) = &game.args {
        lines.push(format!("{pad}args = {};", format_str_list(args)));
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
    if let Some(profiles) = &game.profiles {
        lines.push(format!("{pad}profiles = {};", format_str_list(profiles)));
    }
    if !game.companions.is_empty() {
        push_companions(lines, &game.companions, indent);
    }
    if let Some(saves) = &game.saves {
        lines.push(format!("{pad}saves = {};", format_str_list(saves)));
    }
    if let Some(backup) = game.save_backup {
        lines.push(format!("{pad}saveBackup = {backup};"));
    }
    if let Some(title) = &game.ludusavi_name {
        lines.push(format!("{pad}ludusaviName = {};", nix_string(title)));
    }
    push_profile_fields(lines, &game.overrides, indent);
}

fn push_companions(
    lines: &mut Vec<String>,
    companions: &BTreeMap<String, crate::config::CompanionConfig>,
    indent: usize,
) {
    let pad = " ".repeat(indent);
    let entry_pad = " ".repeat(indent + 2);
    let field_pad = " ".repeat(indent + 4);
    lines.push(format!("{pad}companions = {{"));
    for (name, companion) in companions {
        let key = nix_attr_key(name);
        lines.push(format!("{entry_pad}{key} = {{"));
        if let Some(exe) = &companion.exe {
            lines.push(format!("{field_pad}exe = {};", nix_string(exe)));
        }
        if let Some(args) = &companion.args {
            lines.push(format!("{field_pad}args = {};", format_str_list(args)));
        }
        if let Some(dir) = &companion.working_dir {
            lines.push(format!("{field_pad}workingDir = {};", nix_string(dir)));
        }
        if let Some(auto_start) = companion.auto_start {
            lines.push(format!("{field_pad}autoStart = {auto_start};"));
        }
        if let Some(in_prefix) = companion.in_prefix {
            lines.push(format!("{field_pad}inPrefix = {in_prefix};"));
        }
        if let Some(delay_ms) = companion.delay_ms {
            lines.push(format!("{field_pad}delayMs = {delay_ms};"));
        }
        if let Some(kill_on_exit) = companion.kill_on_exit {
            lines.push(format!("{field_pad}killOnExit = {kill_on_exit};"));
        }
        if !companion.env.is_empty() {
            push_env_map(lines, &companion.env, indent + 4);
        }
        lines.push(format!("{entry_pad}}};"));
    }
    lines.push(format!("{pad}}};"));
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
    if let Some(gs) = &profile.gamescope
        && !is_gamescope_empty(gs)
    {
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
    if items.is_empty() {
        return "[ ]".to_owned();
    }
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
    if NIX_KEYWORDS.contains(&key) {
        return nix_string(key);
    }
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
    fn exports_game_with_camel_case_nix_options_and_quotes_keywords() {
        let game = GameConfig {
            exe: Some("/var/games/elden/game.exe".into()),
            runner: Some("ge".into()),
            umu_id: Some("umu-1245620".into()),
            profiles: Some(vec!["hdr".into()]),
            overrides: Profile {
                env: BTreeMap::from([
                    ("PROTON_ENABLE_NVAPI".into(), "1".into()),
                    ("in".into(), "quoted".into()),
                ]),
                gamemode: Some(true),
                gamescope: Some(GamescopeConfig::default()),
                ..Profile::default()
            },
            ..GameConfig::default()
        };

        let nix = export_game_nix("in", &game);
        assert!(nix.contains("programs.rigg.games.\"in\" = {"));
        assert!(nix.contains("\"in\" = \"quoted\";"));
        assert!(!nix.contains("gamescope = {"));
        assert!(nix.contains("exe = \"/var/games/elden/game.exe\";"));
        assert!(nix.contains("runner = \"ge\";"));
        assert!(nix.contains("umuId = \"umu-1245620\";"));
        assert!(nix.contains("profiles = [ \"hdr\" ];"));
    }
}
