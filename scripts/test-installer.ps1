# Installs Downdraft like a user would, tries it out in Firefox and Chrome and removes it.
# Changes the current user's installation, so it is meant for build servers.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for build servers.' }

$dir = "$env:LOCALAPPDATA\Downdraft"
$exe = "$dir\downdraft.exe"
$hostKey = 'HKCU:\Software\Mozilla\NativeMessagingHosts\io.github.strongegurke.downdraft'
$failed = $false
function Test-That($Condition, $What) {
    if ($Condition) { "ok   $What" } else { "FAIL $What"; $script:failed = $true }
}
function Wait-For([scriptblock]$Check, $Seconds = 60) {
    for ($i = 0; $i -lt $Seconds * 4; $i++) { if (& $Check) { return $true }; Start-Sleep -Milliseconds 250 }
    return $false
}
function Stop-App { Get-Process downdraft -ErrorAction Ignore | Stop-Process -Force; Start-Sleep 1 }

# A double click, nothing else.
$clock = [Diagnostics.Stopwatch]::StartNew()
Start-Process $Setup
Test-That (Wait-For { Get-Process downdraft -ErrorAction Ignore }) 'the installer asks nothing and opens the app'
"     after $([int]$clock.Elapsed.TotalSeconds) seconds"
Test-That (Wait-For { -not (Get-Process *-setup -ErrorAction Ignore) }) 'and closes itself'
foreach ($f in 'LICENSE.txt', 'THIRD-PARTY-NOTICES.md', 'DISCLAIMER.md', 'PRIVACY.md') { Test-That (Test-Path "$dir\$f") "$f is included" }
Test-That (Wait-For { Test-Path $hostKey } 20) 'Firefox knows the helper'
$manifest = Get-Content (Get-ItemPropertyValue $hostKey '(default)') -Raw | ConvertFrom-Json
Test-That ($manifest.path -eq $exe) 'and it is the installed program'
Test-That (Test-Path 'HKCU:\Software\Downdraft\Capabilities') 'Windows offers it for magnet links'

$tray = Start-Job { param($exe) & $exe } -ArgumentList $exe
Start-Sleep 3
$running = { @(Get-CimInstance Win32_Process -Filter "Name='downdraft.exe'") }
$windows = { @(& $running | Where-Object CommandLine -like '*--window*') }
Test-That (@(& $running).Count - @(& $windows).Count -eq 1) 'a second start does not open a second app'
Test-That (@(& $windows).Count -eq 1) 'nor a second window'
Test-That (Wait-For { Get-Process downdraft | Where-Object MainWindowTitle -eq 'Downdraft' } 20) 'the window is drawn'
$null = (Get-Process downdraft | Where-Object MainWindowTitle -eq 'Downdraft').CloseMainWindow()
Test-That (Wait-For { @(& $running).Count -eq 1 } 20) 'closing it leaves only the program in the background'
Stop-App

node scripts/test-firefox.mjs 'C:\Program Files\Mozilla Firefox\firefox.exe' $exe dist-extension/firefox $env:RUNNER_TEMP
Test-That ($LASTEXITCODE -eq 0) 'it works together with Firefox'
Stop-App

node scripts/test-chromium.mjs 'C:\Program Files\Google\Chrome\Application\chrome.exe' $exe dist-extension/chrome $env:RUNNER_TEMP
Test-That ($LASTEXITCODE -eq 0) 'it works together with Chrome'
Stop-App

# Installing over a running version is what an update does.
Start-Process $exe '--hidden'
Start-Sleep 3
# Not `-Wait`, which would also wait for the app it starts.
$null = (Start-Process $Setup '/S /UPDATE /R /ARGS --hidden' -PassThru).WaitForExit(120000)
Test-That (Wait-For { Get-Process downdraft -ErrorAction Ignore } 20) 'a silent update restarts the app'
Test-That (Test-Path $hostKey) 'and keeps the registration'
Stop-App

Start-Process "$dir\uninstall.exe" '/S' -Wait
Test-That (Wait-For { -not (Test-Path $exe) } 30) 'uninstalling removes the program'
Start-Sleep 2
foreach ($k in $hostKey, 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\io.github.strongegurke.downdraft', 'HKCU:\Software\Downdraft\Capabilities', 'HKCU:\Software\Classes\Downdraft.Magnet') {
    Test-That (-not (Test-Path $k)) "and $k"
}
if ($failed) { exit 1 }
