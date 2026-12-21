//! Shell completion scripts for `rigg`.

use crate::cli::Shell;

const BASH: &str = r#"_rigg_completions() {
    local cur="${COMP_WORDS[COMP_CWORD]}"
    if [[ ${COMP_CWORD} -eq 1 ]]; then
        COMPREPLY=( $(compgen -W "run explain steam-compat shell exec deps fixes logs saves export-nix validate profiles runners games ps kill completions help version --skill --help --version" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "deps" && ${COMP_CWORD} -eq 2 ]]; then
        COMPREPLY=( $(compgen -W "add remove list sync catalog pick --install -i" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "fixes" && ${COMP_CWORD} -eq 2 ]]; then
        COMPREPLY=( $(compgen -W "list show apply lookup" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "saves" && ${COMP_CWORD} -eq 2 ]]; then
        COMPREPLY=( $(compgen -W "list link snapshot backup restore" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "logs" && "$cur" == -* ]]; then
        COMPREPLY=( $(compgen -W "-l --list --path -n --lines --help" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "completions" && ${COMP_CWORD} -eq 2 ]]; then
        COMPREPLY=( $(compgen -W "bash zsh fish" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "explain" && "$cur" == -* ]]; then
        COMPREPLY=( $(compgen -W "--steam-compat --game --env --help" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "exec" && "$cur" == -* ]]; then
        COMPREPLY=( $(compgen -W "--in-prefix --native --env --help" -- "$cur") )
    elif [[ "${COMP_WORDS[1]}" == "validate" ]]; then
        if [[ "$cur" == -* ]]; then
            COMPREPLY=( $(compgen -W "--partial --help" -- "$cur") )
        else
            COMPREPLY=( $(compgen -f -- "$cur") )
        fi
    elif [[ "${COMP_WORDS[1]}" == "export-nix" && "$cur" == -* ]]; then
        COMPREPLY=( $(compgen -W "--file --help" -- "$cur") )
    fi
}
complete -F _rigg_completions rigg
"#;

const ZSH: &str = r#"#compdef rigg

_rigg() {
    local context state line
    typeset -A opt_args

    _arguments -C \
        '(-h --help)'{-h,--help}'[Print usage information]' \
        '(-V --version)'{-V,--version}'[Print version]' \
        '--skill[Print agent skill manual]' \
        '1:command:->cmds' \
        '*::arg:->args'

    case "$state" in
        cmds)
            local -a commands
            commands=(
                'run:Launch a command through the rigg pipeline'
                'explain:Show the resolved launch plan and setting provenance'
                'steam-compat:Steam Play compatibility tool entry point'
                'shell:Open a shell with a game environment and WINEPREFIX'
                'exec:Run a companion or executable inside a game prefix'
                'deps:Manage winetricks deps interactively (fzf) or directly'
                'fixes:Browse, apply, or look up game fix recipes (built-in & Lutris)'
                'logs:Inspect per-run captured game logs'
                'saves:Manage external savegame symlinks, snapshots, and ludusavi backups'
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
            ;;
        args)
            case "${line[1]}" in
                deps)
                    local -a deps_cmds
                    deps_cmds=(
                        'add:Add winetricks verbs to a game'
                        'remove:Remove winetricks verbs from a game'
                        'list:List resolved winetricks verbs for a game'
                        'sync:Install resolved winetricks verbs for a game'
                        'catalog:List curated winetricks verbs'
                        'pick:Open fzf picker for a game'
                    )
                    _describe 'deps command' deps_cmds
                    ;;
                fixes)
                    local -a fixes_cmds
                    fixes_cmds=(
                        'list:List built-in game fix recipes'
                        'show:Show details of a built-in fix'
                        'apply:Apply a built-in fix to overrides.toml'
                        'lookup:Look up fixes from Lutris API on demand'
                    )
                    _describe 'fixes command' fixes_cmds
                    ;;
                logs)
                    _arguments '(-l --list)'{-l,--list}'[List recorded logs]' '--path[Print latest log path]' '(-n --lines)'{-n,--lines}'[Show last N lines]:lines:'
                    ;;
                saves)
                    local -a saves_cmds
                    saves_cmds=(
                        'list:List configured savegame mounts'
                        'link:Link or migrate prefix save paths into saves_dir'
                        'snapshot:Create a copy-on-write snapshot of external saves'
                        'backup:Back up saves with ludusavi'
                        'restore:Restore saves with ludusavi'
                    )
                    _describe 'saves command' saves_cmds
                    ;;
                completions)
                    _values 'shell' bash zsh fish
                    ;;
                validate)
                    _arguments '--partial[Skip cross-layer profile/runner checks]' '1:config file:_files'
                    ;;
                export-nix)
                    _arguments '--file=[Export from a specific file]:file:_files'
                    ;;
                explain)
                    _arguments '--steam-compat[Explain Steam compatibility tool launch]' '--game=[Force game entry]:game:' '--env=[Set env var]:KEY=VALUE:'
                    ;;
                exec)
                    _arguments '--in-prefix[Run inside Wine/Proton prefix]' '--native[Run natively]' '--env=[Set env var]:KEY=VALUE:' '*:file:_files'
                    ;;
            esac
            ;;
    esac
}

_rigg "$@"
"#;

const FISH: &str = r#"complete -c rigg -n "__fish_use_subcommand" -f -a "run" -d "Launch a command through the rigg pipeline"
complete -c rigg -n "__fish_use_subcommand" -f -a "explain" -d "Show the resolved launch plan and provenance"
complete -c rigg -n "__fish_use_subcommand" -f -a "steam-compat" -d "Steam Play compatibility tool entry point"
complete -c rigg -n "__fish_use_subcommand" -f -a "shell" -d "Open a shell with a game environment and WINEPREFIX"
complete -c rigg -n "__fish_use_subcommand" -f -a "exec" -d "Run a companion or executable inside a game prefix"
complete -c rigg -n "__fish_use_subcommand" -f -a "deps" -d "Manage winetricks deps via fzf or CLI"
complete -c rigg -n "__fish_use_subcommand" -f -a "fixes" -d "Browse, apply, or look up game fixes (built-in & Lutris)"
complete -c rigg -n "__fish_seen_subcommand_from fixes; and not __fish_seen_subcommand_from list show apply lookup" -f -a "list show apply lookup"
complete -c rigg -n "__fish_seen_subcommand_from fixes; and __fish_seen_subcommand_from apply" -l as -r -d "Target game name in overrides.toml"
complete -c rigg -n "__fish_seen_subcommand_from fixes; and __fish_seen_subcommand_from lookup" -l apply -r -d "Apply Lutris fix as game name"
complete -c rigg -n "__fish_use_subcommand" -l skill -d "Print agent skill manual"
complete -c rigg -n "__fish_use_subcommand" -f -a "logs" -d "Inspect per-run captured game logs"
complete -c rigg -n "__fish_seen_subcommand_from logs" -s l -l list -d "List recorded logs for a game"
complete -c rigg -n "__fish_seen_subcommand_from logs" -l path -d "Print path to latest log file"
complete -c rigg -n "__fish_seen_subcommand_from logs" -s n -l lines -r -d "Show last N lines"
complete -c rigg -n "__fish_use_subcommand" -f -a "saves" -d "Manage external savegame symlinks, snapshots, and ludusavi backups"
complete -c rigg -n "__fish_seen_subcommand_from saves; and not __fish_seen_subcommand_from list link snapshot backup restore" -f -a "list link snapshot backup restore"
complete -c rigg -n "__fish_use_subcommand" -f -a "export-nix" -d "Export local overrides.toml as a Nix snippet"
complete -c rigg -n "__fish_use_subcommand" -f -a "validate" -d "Validate merged config or a specific file"
complete -c rigg -n "__fish_use_subcommand" -f -a "profiles" -d "List configured profiles and host defaults"
complete -c rigg -n "__fish_use_subcommand" -f -a "runners" -d "List registered compatibility runners"
complete -c rigg -n "__fish_use_subcommand" -f -a "games" -d "List configured games"
complete -c rigg -n "__fish_use_subcommand" -f -a "ps" -d "List active rigg systemd scopes"
complete -c rigg -n "__fish_use_subcommand" -f -a "kill" -d "Stop an active rigg systemd scope"
complete -c rigg -n "__fish_use_subcommand" -f -a "completions" -d "Generate shell completions"
complete -c rigg -n "__fish_use_subcommand" -f -a "help" -d "Print usage information"
complete -c rigg -n "__fish_use_subcommand" -f -a "version" -d "Print version"
complete -c rigg -n "__fish_seen_subcommand_from deps; and not __fish_seen_subcommand_from add remove rm list sync catalog pick" -f -a "add remove list sync catalog pick"
complete -c rigg -n "__fish_seen_subcommand_from deps" -s i -l install -d "Install deps immediately via winetricks"
complete -c rigg -n "__fish_seen_subcommand_from completions; and not __fish_seen_subcommand_from bash zsh fish" -f -a "bash zsh fish"
complete -c rigg -n "__fish_seen_subcommand_from validate" -l partial -d "Skip cross-layer profile/runner checks"
complete -c rigg -n "__fish_seen_subcommand_from validate" -F
complete -c rigg -n "__fish_seen_subcommand_from export-nix" -l file -r -F -d "Export from a specific file"
complete -c rigg -n "__fish_seen_subcommand_from explain" -l steam-compat -d "Explain Steam compatibility tool launch"
complete -c rigg -n "__fish_seen_subcommand_from explain run" -l game -r -d "Force game entry"
complete -c rigg -n "__fish_seen_subcommand_from explain run exec shell" -l env -r -d "Set environment variable (KEY=VALUE)"
complete -c rigg -n "__fish_seen_subcommand_from exec" -l in-prefix -d "Run inside Wine/Proton prefix"
complete -c rigg -n "__fish_seen_subcommand_from exec" -l native -d "Run natively"
complete -c rigg -n "__fish_seen_subcommand_from exec" -F
"#;

pub(crate) fn script(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => BASH,
        Shell::Zsh => ZSH,
        Shell::Fish => FISH,
    }
}
