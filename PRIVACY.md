# Privacy

Downdraft has no servers of its own, no accounts, no telemetry, no analytics and no advertising. The developers receive no data
about you.

## What stays on your PC

Your list, settings and credentials are stored in `%LOCALAPPDATA%\io.github.strongegurke.downdraft`. Passwords, API keys and cookies are
encrypted with your Windows account (DPAPI) and are never shown again in the app. You can have finished downloads removed from
the list after some days or on exit, and private downloads never stay in it.

## Whom Downdraft contacts

| When | Who | Turn it off |
| --- | --- | --- |
| You download something | the servers, peers, trackers or news servers involved | – |
| Every 12 hours | GitHub, to look for a new version | Settings, General, Update automatically |
| You add a cloud account or storage | that provider, with your key | remove the account |
| You press **Test** for a connection | `check.torproject.org`, which answers with your visible address | – |
| You load a video from a page | that site, through yt-dlp | – |
| Every few days, if you use yt-dlp | GitHub, to update yt-dlp | uninstall yt-dlp |
| You use VirusTotal | VirusTotal (Google), with your key and the checksum of the file | Settings, Privacy & safety |
| You share a finished torrent | its trackers and other participants | Settings, Torrent & Usenet |
| You install a helper program | its publisher (The Tor Project, rclone, Proton; 7-Zip, yt-dlp, FFmpeg and Deno on GitHub) | – |

Everyone you connect to sees your IP address, or that of your VPN, proxy or Tor. The privacy policies of those services apply.
The window is drawn by Microsoft's WebView2 runtime, which is part of Windows and has settings of its own.

If you choose a protected connection (VPN, proxy or Tor) and it is not available, downloads wait. They never fall back to the
direct connection.

## Virus scan

Files are checked by Microsoft Defender on your PC. Depending on your Windows settings, Defender itself may send samples to
Microsoft.

With a key of your own you can also ask VirusTotal. Normally only the SHA-256 checksum is sent. If you turn on uploading, unknown files
up to 32 MB are sent as well, without their name, and VirusTotal shares them with its partners. Private downloads are never checked there.

## Playing from the cloud

The player in the app only talks to Downdraft on your PC, which fetches the data along your chosen route. Nothing is saved.

## Browser extension

The extension hands the address of a download, its file name, the page it came from and the site's cookies to the Downdraft app
on the same PC, because downloads behind a login need them. For this it uses the browser's native messaging. It sends nothing to
anyone else and ignores private windows. The list of media on a page is only kept until you close the tab.
