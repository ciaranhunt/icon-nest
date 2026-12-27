# PowerShell can return before a GUI process writes its output. Own the pipe
# and wait for the process, including when checking an installed path with spaces.
function Read-IconNestVersion([string]$Executable) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = (Resolve-Path -LiteralPath $Executable -ErrorAction Stop).Path
    $info.Arguments = '--version'
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $process = [Diagnostics.Process]::Start($info)
    try {
        $output = $process.StandardOutput.ReadToEndAsync()
        if (!$process.WaitForExit(15000)) {
            $process.Kill()
            throw "$Executable --version timed out"
        }
        if ($process.ExitCode -ne 0) { throw "$Executable exited with $($process.ExitCode)" }
        return $output.GetAwaiter().GetResult().Trim()
    } finally {
        $process.Dispose()
    }
}
