# Privacy

Downdraft has no servers of its own, no accounts, no telemetry, no analytics and no advertising. The developers receive no data
about you.

## What stays on your PC

Your list, settings and credentials are stored in `%LOCALAPPDATA%\io.github.strongegurke.downdraft`. Passwords, API keys and cookies are
encrypted with your Windows account (DPAPI) and are never shown again in the app. That includes the keys of your search sources and the
trackers you add. You can have finished downloads removed from
the list after some days or on exit, and private downloads never stay in it.

The history of finished downloads (turn it off under Settings, General) and what has worked for each website (Settings, Transfers)
stay in the same folder. Neither holds cookies, passwords or keys, addresses in the history are stripped of parts that look like
one, and private downloads are in neither. Both follow "remove after some days" and "clear on exit" for the history. An export of
the history contains no addresses and no folders. A backup contains your settings, but no cookies and no proxy
sign-in. Keys and passwords are only in it if you type a password for them, and then encrypted with that password.

## Whom Downdraft contacts

| When | Who | Turn it off |
| --- | --- | --- |
| You download something | the servers, peers, trackers or news servers involved | – |
| Every 12 hours | GitHub, to look for a new version | Settings, General, Update automatically |
| You add a cloud account or storage | that provider, with your key | remove the account |
| You add a torrent and have chosen a cloud account for torrents, or you press **Ask services** | the providers that can tell whether they have it, with its hash or link | Settings, Cloud accounts |
| You search | only the sources you have added and turned on, see below | Settings, Search sources |
| You allow logos of other sites (off at first) | the site the download comes from, along the same route | Settings, Appearance |
| You add trackers of your own | those trackers | remove them |
| You press **Test** for a connection | `check.torproject.org`, which answers with your visible address | – |
| You load a video from a page | that site, through yt-dlp | – |
| Every few days, if you use yt-dlp | GitHub, to update yt-dlp | uninstall yt-dlp |
| You use VirusTotal | VirusTotal (Google), with your key and the checksum of the file | Settings, Privacy & safety |
| You share a finished torrent | its trackers and other participants | Settings, Torrent & Usenet |
| You install a helper program | its publisher (The Tor Project, rclone, Proton; 7-Zip, yt-dlp, FFmpeg and Deno on GitHub) | – |

Everyone you connect to sees your IP address, or that of your VPN, proxy or Tor. The privacy policies of those services apply.
The window is drawn by Downdraft itself. Only the video player uses Microsoft's WebView2 runtime, which is part of Windows and has
settings of its own.

If you choose a protected connection (VPN, proxy or Tor) and it is not available, downloads wait. They never fall back to the
direct connection.

## Notifications and the program in front

Windows notifications about downloads stay in the Windows notification centre until you clear them. Private downloads are never
named in them, and "Hide file names in notifications" leaves out every name. If you list programs for the focus mode, Downdraft
looks every few seconds at the file name of the program in front, only while there is something to download. The name is not
stored or sent anywhere. Without such a list no program names are read.

## Search

Downdraft comes without any source. A search goes to the sources you have added and to nobody else. Sources on this PC or in your home
network are asked directly, all others along the route for torrents and Usenet. Keys are only sent to their own source, and outside of your
home network only encrypted. Downdraft keeps no history of your searches. If you connect Prowlarr, its own settings decide how it reaches
its indexers.

## Logos and flags

Logos of well-known sites and the table that knows the country of an address are part of the program. Nothing is asked for them, and the
addresses of peers never leave your PC. If you allow other logos, only the site itself is asked, never a logo service, and the
answer is kept for 60 days. Private downloads are left out.

## Virus scan

Files are checked by Microsoft Defender on your PC. Depending on your Windows settings, Defender itself may send samples to
Microsoft.

With a key of your own you can also ask VirusTotal. Normally only the SHA-256 checksum is sent. If you turn on uploading, unknown files
up to 32 MB are sent as well, without their name, and VirusTotal shares them with its partners. Private downloads are never checked there.

## Playing

The player only talks to Downdraft on your PC, which fetches the data along your chosen route. Nothing is saved except
what you are downloading anyway. The player remembers position, volume and speed in its own window on this PC, not for private
downloads and not if the history is off.

## Browser extension

The extension hands the address of a download, its file name, the page it came from and the site's cookies to the Downdraft app
on the same PC, because downloads behind a login need them. For this it uses the browser's native messaging. It sends nothing to
anyone else. It does not watch private tabs; a download you send from a private window is marked private and leaves no history.
The list of media on a page is only kept until you close the tab.
