# Filo terminal capture for bash and zsh.
# Source from your shell profile:  . /path/to/filo/hooks/filo.bash.sh
__filo_bin="${FILO_BIN:-filo}"
if command -v "$__filo_bin" >/dev/null 2>&1; then
  __filo_spool=""
  __filo_spool_pwd=""
  __filo_last_flush=0
  __filo_find_spool() {
    if [ "$PWD" = "$__filo_spool_pwd" ] && [ -n "$__filo_spool" ]; then return 0; fi
    __filo_spool=""
    __filo_spool_pwd="$PWD"
    local d="$PWD"
    while [ -n "$d" ]; do
      if [ -d "$d/.filo/session" ]; then
        __filo_spool="$d/.filo/session/commands.spool"
        return 0
      fi
      d="${d%/*}"
    done
    return 1
  }
  __filo_report() {
    local ec="$1" cmd="$2" dur="$3" now
    __filo_find_spool || return 0
    cmd="${cmd//$'\n'/ }"
    cmd="${cmd//$'\t'/ }"
    printf '%s\t%s\t%s\n' "$ec" "$dur" "$cmd" >> "$__filo_spool"
    now="${EPOCHREALTIME/./}"
    [ -n "$now" ] || now=$((SECONDS * 1000000))
    if [ $((now - __filo_last_flush)) -gt 2000000 ]; then
      __filo_last_flush="$now"
      ( "$__filo_bin" capture drain >/dev/null 2>&1 & )
    fi
  }
  if [ -n "$ZSH_VERSION" ]; then
    zmodload zsh/datetime 2>/dev/null
    autoload -Uz add-zsh-hook
    __filo_preexec() { __filo_cmd="$1"; __filo_t0="${EPOCHREALTIME/./}"; }
    __filo_precmd() {
      local ec=$?
      [ -n "$__filo_cmd" ] || return 0
      local cmd="$__filo_cmd" t0="$__filo_t0" dur=0 t1
      __filo_cmd=""
      if [ -n "$t0" ]; then
        t1="${EPOCHREALTIME/./}"
        [ -n "$t1" ] && dur=$(( (t1 - t0) / 1000 ))
      fi
      __filo_report "$ec" "$cmd" "$dur"
    }
    add-zsh-hook preexec __filo_preexec
    add-zsh-hook precmd __filo_precmd
  else
    __filo_in_prompt=0
    __filo_preexec() {
      [ "$__filo_in_prompt" = "1" ] && return 0
      [ -n "$COMP_LINE" ] && return 0
      case "$BASH_COMMAND" in __filo_*) return 0 ;; esac
      __filo_cmd="$BASH_COMMAND"
      __filo_t0="${EPOCHREALTIME/./}"
    }
    __filo_precmd() {
      local ec=$?
      __filo_in_prompt=1
      if [ -n "$__filo_cmd" ]; then
        local cmd="$__filo_cmd" t0="$__filo_t0" dur=0 t1
        __filo_cmd=""
        if [ -n "$t0" ]; then
          t1="${EPOCHREALTIME/./}"
          [ -n "$t1" ] && dur=$(( (t1 - t0) / 1000 ))
        fi
        __filo_report "$ec" "$cmd" "$dur"
      fi
      __filo_in_prompt=0
      return $ec
    }
    trap '__filo_preexec' DEBUG
    PROMPT_COMMAND="__filo_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
  fi
fi
