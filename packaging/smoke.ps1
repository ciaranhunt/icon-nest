# Run only on a disposable Windows runner with a clean profile.
$ErrorActionPreference = 'Stop'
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
function Invoke-Setup($file) {
    $process = Start-Process -FilePath $file -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$file failed with exit code $($process.ExitCode)" }
    Assert-Layout
}
function Test-Binaries($dir) {
    foreach ($name in 'icon-nest', 'icon-nest-guard') {
        $exe = Join-Path $dir "$name.exe"
        if ((Get-FileHash $exe).Hash -ne (Get-FileHash "package\$name.exe").Hash) { throw "$exe mismatch" }
        $actual = & $exe --version
        if ($LASTEXITCODE -ne 0 -or $actual -ne "$name $env:APP_VERSION") { throw "$exe failed" }
        Write-Host "$dir -> $actual"
    }
}
Expand-Archive "package\$base.zip" $portable
Test-Binaries $portable
foreach ($pass in 1, 2) {
    Invoke-Setup $setup.Path
    Test-Binaries $install
    if (!(Test-Path $shortcut)) { throw 'Missing Start menu shortcut' }
    Write-Host "Install pass $pass preserved layout and installed both binaries"
}
$uninstaller = Get-ChildItem "$install\unins*.exe" -File | Select-Object -First 1
Invoke-Setup $uninstaller.FullName
foreach ($path in "$install\icon-nest.exe", "$install\icon-nest-guard.exe", $shortcut) {
    if (Test-Path $path) { throw "Uninstall left $path" }
}
Write-Host 'Uninstalled both executables and shortcut. Existing layout SHA256 unchanged.'
