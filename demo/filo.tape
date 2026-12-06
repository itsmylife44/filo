# README demo GIF. Record with:  vhs demo/filo.tape   (writes demo/filo.gif)
# Requires: vhs (brew install vhs) and filo on PATH (brew install itsmylife44/filo/filo).

Output demo/filo.gif

Set Shell "bash"
Set FontSize 18
Set Width 1200
Set Height 720
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

# --- setup, not recorded ---
Hide
Type "bash demo/setup.sh /tmp/billing-service >/dev/null && cd /tmp/billing-service && export PS1='\[\e[1;35m\]billing-service \[\e[0m\]$ ' && clear"
Enter
Sleep 1s
Show

# --- 1. one-time setup ---
Type "# one-time setup: hooks, MCP, agent integrations"
Enter
Type "filo init"
Enter
Sleep 4s
Hide
Type "clear"
Enter
Show

# --- 2. work normally ---
Type "# work normally... decisions and dead ends get recorded"
Enter
Type `filo note "SQLite for the invoice index" --kind decision --why "local-first, zero ops"`
Enter
Sleep 700ms
Type `filo note "Redis cache for invoices" --kind discarded --why "memory blowup on large exports"`
Enter
Sleep 700ms
Type `filo note "wire CSV export into the API" --kind todo`
Enter
Sleep 700ms
Type "filo run -- bash tests/test_export.sh"
Enter
Sleep 2500ms
Hide
Type "clear"
Enter
Show

# --- 3. switch agents ---
Type "# switching agents? hand off the whole context"
Enter
Type "filo handoff"
Enter
Sleep 6s
Type "# paste into Claude Code, Codex, Cursor... it already knows"
Sleep 3s
