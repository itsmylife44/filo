# Filo terminal capture for fish.
# Source from config.fish:  source /path/to/filo/hooks/filo.fish
if not set -q FILO_BIN
    set -g FILO_BIN filo
end
if command -v $FILO_BIN >/dev/null 2>&1
    function __filo_preexec --on-event fish_preexec
        set -g __filo_cmd $argv[1]
    end
    function __filo_postexec --on-event fish_postexec
        set -l ec $status
        set -l cmd $__filo_cmd
        set -e __filo_cmd
        test -n "$cmd"; or return 0
        command $FILO_BIN capture command --command "$cmd" --exit-code $ec --duration-ms $CMD_DURATION >/dev/null 2>&1 &
        disown 2>/dev/null
    end
end
