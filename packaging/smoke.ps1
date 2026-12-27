# Run only on a disposable Windows runner with a clean profile.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/read-version.ps1"
$base = "icon-nest-$env:APP_VERSION-windows-x64"
$setup = Resolve-Path "package\$base-setup.exe"
$install = "$env:LOCALAPPDATA\Programs\Icon Nest"
$layout = "$env:APPDATA\IconNest\layout.json"
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Icon Nest.lnk'
$portable = "$env:RUNNER_TEMP\portable"
if ((Test-Path $layout) -or (Test-Path $install) -or (Test-Path $shortcut)) {
    throw 'An empty Icon Nest profile is required'
}
New-Item -ItemType Directory -Force (Split-Path $layout) | Out-Null
'{"schema_version":1,"fences":[{"id":"27e81439-a800-492a-bccc-f22a7834a103","name":"Work","monitor_key":"primary","origin":{"x":80,"y":120},"size":{"width":320,"height":240},"icon_alignment":"fill"}]}' | Set-Content -Encoding utf8NoBOM $layout
$before = (Get-FileHash $layout).Hash
function Assert-Layout {
    if ((Get-FileHash $layout).Hash -ne $before) { throw 'Existing layout changed' }
}
function Invoke-Setup($file, $extra = '') {
    $process = Start-Process -FilePath $file -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART $extra" -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$file failed with exit code $($process.ExitCode)" }
    Assert-Layout
}
function Test-Binaries($dir) {
    foreach ($name in 'icon-nest', 'icon-nest-guard') {
        $exe = Join-Path $dir "$name.exe"
        if ((Get-FileHash $exe).Hash -ne (Get-FileHash "package\$name.exe").Hash) { throw "$exe mismatch" }
        # Windows allocates a console before main for IMAGE_SUBSYSTEM_WINDOWS_CUI.
        $pe = [IO.File]::ReadAllBytes($exe)
        $header = [BitConverter]::ToInt32($pe, 0x3c)
        if ([BitConverter]::ToUInt16($pe, $header + 24 + 68) -ne 2) {
            throw "$name must use IMAGE_SUBSYSTEM_WINDOWS_GUI"
        }
        $actual = Read-IconNestVersion $exe
        if ($actual -ne "$name $env:APP_VERSION") { throw "$exe failed" }
        Write-Host "$dir -> $actual SHA256 $((Get-FileHash $exe).Hash)"
    }
}
Get-FileHash -Path $setup.Path, "package\$base.zip" | ForEach-Object { Write-Host "$($_.Path) SHA256 $($_.Hash)" }
Expand-Archive "package\$base.zip" $portable
Test-Binaries $portable
foreach ($pass in 1, 2) {
    Invoke-Setup $setup.Path
    Test-Binaries $install
    if (!(Test-Path $shortcut)) { throw 'Missing Start menu shortcut' }
    Write-Host "Install pass $pass preserved layout and installed both binaries"
}
# Guard can briefly outlive the main mutex. Refuse to write while it is busy.
$heldGuard = [IO.File]::Open("$install\icon-nest-guard.exe", 'Open', 'Read', 'Read')
try {
    $blocked = Start-Process $setup.Path -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
    if ($blocked.ExitCode -ne 7) { throw "Guard lock did not block PrepareToInstall ($($blocked.ExitCode))" }
    Assert-Layout
} finally { $heldGuard.Dispose() }
Write-Host 'Guard-only file lock blocked installation before replacement'

# Use the installed guard and a GPU-free main process with the real IPC server.
$main = "$install\icon-nest.exe"
Copy-Item "target\$env:CARGO_BUILD_TARGET\release\examples\upgrade_fixture.exe" $main -Force
$running = Start-Process $main -PassThru
$ready = "$env:RUNNER_TEMP\upgrade-ready"
for ($i=0; $i -lt 100 -and !(Test-Path $ready); $i++) { Start-Sleep -Milliseconds 100 }
$guard = Get-Process -Id ([int](Get-Content $ready))
$decline = Start-Process $setup.Path -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($decline.ExitCode -ne 7 -or $running.HasExited -or $guard.HasExited) { throw 'Setup did not respect missing consent' }
Assert-Layout
Write-Host 'Without consent both processes remained running and layout was unchanged'
Invoke-Setup $setup.Path '/EXITICONNEST=1'
if (!$running.WaitForExit(5000) -or $running.ExitCode -ne 0 -or !$guard.WaitForExit(5000)) { throw 'Graceful shutdown failed' }
if ((Get-Content "$env:USERPROFILE\upgrade-session.json" -Raw | ConvertFrom-Json).status -ne 'restored') { throw 'Session not restored' }
Test-Binaries $install
Write-Host 'Running upgrade passed with real IPC and watchdog, restored marker, both binaries and unchanged layout'
$uninstaller = Get-ChildItem "$install\unins*.exe" -File | Select-Object -First 1
Invoke-Setup $uninstaller.FullName
foreach ($path in "$install\icon-nest.exe", "$install\icon-nest-guard.exe", $shortcut) {
    if (Test-Path $path) { throw "Uninstall left $path" }
}
Write-Host 'Uninstalled both executables and shortcut. Existing layout SHA256 unchanged.'
