# Installs the release before the latest one and waits for it to replace itself.
# Meant for build servers.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for build servers.' }

$latest, $before = gh release list --exclude-drafts --exclude-pre-releases --limit 2 --json tagName --jq '.[].tagName' | ForEach-Object { $_.TrimStart('v') }
gh release download "v$before" --pattern '*-setup.exe' --dir $env:RUNNER_TEMP
$Setup = "$env:RUNNER_TEMP\Downdraft-v$before-setup.exe"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Downdraft'
$version = { (Get-ItemProperty $key -ErrorAction Ignore).DisplayVersion }
$data = "$env:LOCALAPPDATA\io.github.strongegurke.downdraft"
$null = (Start-Process $Setup '/S' -PassThru).WaitForExit(120000)
"Installed: $(& $version), latest: $latest"
if ((& $version) -ne $before) { throw 'The old version is not installed.' }

$app = Start-Process "$env:LOCALAPPDATA\Downdraft\downdraft.exe" '--hidden' -PassThru
for ($i = 0; $i -lt 120 -and -not (Test-Path "$data\update.bin"); $i++) { Start-Sleep 1 }
if (-not (Test-Path "$data\update.bin")) { throw 'The update was not downloaded.' }
"Downloaded in the background after $i seconds"
# Nobody uses the app, so it installs the update after a few quiet minutes.
for ($i = 0; $i -lt 1200; $i++) {
    if ((& $version) -eq $latest -and (Get-Process downdraft -ErrorAction Ignore | Where-Object Id -ne $app.Id)) { "Now $(& $version), restarted after $i seconds"; exit 0 }
    Start-Sleep 1
}
throw "Still $(& $version)"
