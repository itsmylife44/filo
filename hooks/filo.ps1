# Filo terminal capture for PowerShell.
# Dot-source from $PROFILE:  . /path/to/filo/hooks/filo.ps1
$__filo_name = if ($env:FILO_BIN) { $env:FILO_BIN } else { 'filo' }
$__filo_found = Get-Command $__filo_name -ErrorAction SilentlyContinue
if ($__filo_found) {
    $global:__filo_path = $__filo_found.Source
    $global:__filo_last_id = 0
    $global:__filo_prev_prompt = $function:prompt
    function global:prompt {
        $ok = $?
        $h = Get-History -Count 1
        if ($h -and $h.Id -ne $global:__filo_last_id) {
            $global:__filo_last_id = $h.Id
            $ec = if ($ok) { 0 } elseif ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) { $LASTEXITCODE } else { 1 }
            $dur = if ($h.Duration) { [int64]$h.Duration.TotalMilliseconds } else { 0 }
            $psi = [System.Diagnostics.ProcessStartInfo]::new()
            $psi.FileName = $global:__filo_path
            $psi.UseShellExecute = $false
            $psi.CreateNoWindow = $true
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardError = $true
            foreach ($a in @('capture', 'command', '--command', $h.CommandLine, '--exit-code', "$ec", '--duration-ms', "$dur")) {
                $psi.ArgumentList.Add($a)
            }
            try { [System.Diagnostics.Process]::Start($psi) | Out-Null } catch { }
        }
        if ($global:__filo_prev_prompt) { & $global:__filo_prev_prompt } else { "PS $($executionContext.SessionState.Path.CurrentLocation)> " }
    }
}
