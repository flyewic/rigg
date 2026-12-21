//! Shell completion scripts for `rigg`.

use crate::cli::Shell;

const BASH: &str = r#"_rigg_completions() {
    local cur="${COMP_WORDS[COMP_CWORD]}"
    if [[ ${COMP_CWORD} -eq 1 ]]; then
        COMPREPLY=( $(compgen -W "run explain shell export-nix validate profiles runners games ps kill completions help version" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "completions" && ${COMP_CWORD} -eq 2 ]]; then
        COMPREPLY=( $(compgen -W "bash zsh fish" -- "$cur") )
    fi
}
complete -F _rigg_completions rigg
"#;

const ZSH: &str = r#"#compdef rigg

_rigg() {
    local -a commands
    commands=(
        'run:Launch a command through the rigg pipeline'
        'explain:Show the resolved launch plan and setting provenance'
        'shell:Open a shell with a game environment and WINEPREFIX'
        'export-nix:Export local overrides.toml as a Nix snippet'
        'validate:Validate merged config or a specific JSON/TOML file'
        'profiles:List configured profiles and host defaults'
        'runners:List registered compatibility runners'
        'games:List configured games'
        'ps:List active rigg systemd scopes'
        'kill:Stop an active rigg systemd scope'
        'completions:Generate shell completions'
        'help:Print usage information'
        'version:Print version'
    )
    _describe 'command' commands
}

_rigg "$@"
"#;

const FISH: &str = r#"complete -c rigg -f
complete -c rigg -n "__fish_use_subcommand" -a "run" -d "Launch a command through the rigg pipeline"
complete -c rigg -n "__fish_use_subcommand" -a "explain" -d "Show the resolved launch plan and provenance"
complete -c rigg -n "__fish_use_subcommand" -a "shell" -d "Open a shell with a game environment and WINEPREFIX"
complete -c rigg -n "__fish_use_subcommand" -a "export-nix" -d "Export local overrides.toml as a Nix snippet"
complete -c rigg -n "__fish_use_subcommand" -a "validate" -d "Validate merged config or a specific file"
complete -c rigg -n "__fish_use_subcommand" -a "profiles" -d "List configured profiles and host defaults"
complete -c rigg -n "__fish_use_subcommand" -a "runners" -d "List registered compatibility runners"
complete -c rigg -n "__fish_use_subcommand" -a "games" -d "List configured games"
complete -c rigg -n "__fish_use_subcommand" -a "ps" -d "List active rigg systemd scopes"
complete -c rigg -n "__fish_use_subcommand" -a "kill" -d "Stop an active rigg systemd scope"
complete -c rigg -n "__fish_use_subcommand" -a "completions" -d "Generate shell completions"
complete -c rigg -n "__fish_seen_subcommand_from completions" -a "bash zsh fish"
"#;

pub(crate) fn script(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => BASH,
        Shell::Zsh => ZSH,
        Shell::Fish => FISH,
    }
}
