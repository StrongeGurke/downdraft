# Troubleshooting

## SmartScreen or a virus scanner warns about Downdraft

The builds are not signed with a Windows code signing certificate (see [SIGNING.md](SIGNING.md)). Download only from the
[releases](https://github.com/StrongeGurke/downdraft/releases) and compare the file with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\Downdraft-setup.exe -Algorithm SHA256
```

Use the name of the file you have. If the checksum is right and Microsoft Defender still objects, you can report a false
positive at [Microsoft Security Intelligence](https://www.microsoft.com/en-us/wdsi/filesubmission).

## A threat was found, or a file could not be scanned

The message says what happened to the file. If it was removed by your virus scanner and you are sure it was a false alarm, you can
restore it under Windows Security, Virus & threat protection, Protection history. "Could not be scanned" means that the check did
not run or gave no clear answer, for example because another antivirus program has turned Defender off. The file is kept; check it
yourself before you open it.

## "The chosen protected connection is not available, so nothing was sent"

This is intended: with proxy, VPN or Tor chosen, Downdraft never falls back to a direct connection. Check under
**Settings, Network** that the proxy address is right or that the VPN adapter exists and is connected. Then resume the download.
The diagnosis on the same page shows which step fails.

## Cached only: "not in its cache" or "No service can say"

With cached only, nothing is handed to a cloud service unless it confirms that it has the file already. TorBox, Premiumize.me and
Offcloud can answer that. Real-Debrid and AllDebrid offer no such check, so they are not used in this mode. Turn cached only off
for one download in the add dialog if you want the service to fetch it.

## "A program for this is not installed"

7-Zip, FFmpeg, yt-dlp and the other helpers are loaded on request. Install the missing one where the message points you, or
under the settings page of the feature. A helper is only used if its checksum matches.

## A video page does not work any more

Sites change often. Use **Update yt-dlp now** under **Settings, Videos from pages**.

## The browser extension says the app was not found

Start Downdraft once and check that **Settings, Browser** is turned on. See [EXTENSION.md](EXTENSION.md).

## Downloads are slow

Look at the sidebar: focus mode or a speed limit may be on. Queues and websites can have limits of their own. Some servers allow
only one connection, which the statistics of the download show.

## Moving to another PC or starting over

**Settings** can save a backup and restore it. Keys and passwords are only in it if you give the backup a password. Everything
Downdraft stores is in `%LOCALAPPDATA%\io.github.strongegurke.downdraft`; keys there are tied to your Windows account and cannot
be read after copying the folder to another account or PC.
