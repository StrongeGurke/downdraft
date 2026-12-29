# Installs an old version and waits for it to replace itself with the latest
# release. Meant for build servers.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for build servers.' }

$latest = (gh release view --json tagName --jq .tagName).TrimStart('v')
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Downdraft'
$version = { (Get-ItemProperty $key -ErrorAction Ignore).DisplayVersion }
$data = "$env:LOCALAPPDATA\io.github.strongegurke.downdraft"
$null = (Start-Process $Setup '/S' -PassThru).WaitForExit(120000)
"Installed: $(& $version), latest: $latest"
if ((& $version) -ne '0.1.99') { throw 'The old version is not installed.' }

$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9444'
$app = Start-Process "$env:LOCALAPPDATA\Downdraft\downdraft.exe" -PassThru
for ($i = 0; $i -lt 120 -and -not (Test-Path "$data\update.bin"); $i++) { Start-Sleep 1 }
if (-not (Test-Path "$data\update.bin")) { throw 'The update was not downloaded.' }
"Downloaded in the background after $i seconds"
Start-Sleep 5
node -e @'
const t = (await (await fetch('http://127.0.0.1:9444/json')).json()).find((x) => x.type === 'page');
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: `window.__TAURI_INTERNALS__.invoke('install_update')` } }));
await new Promise((r) => setTimeout(r, 1000));
process.exit();
'@ --input-type=module
for ($i = 0; $i -lt 60; $i++) {
    if ((& $version) -eq $latest -and (Get-Process downdraft -ErrorAction Ignore | Where-Object Id -ne $app.Id)) { "Now $(& $version), restarted after $i seconds"; exit 0 }
    Start-Sleep 1
}
throw "Still $(& $version)"
