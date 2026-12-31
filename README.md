<p align="center"><img src="docs/icon.svg" width="96" alt=""></p>
<h1 align="center">Downdraft</h1>
<p align="center">A fast, modern download manager for Windows. Free, open source, written in Rust, window included.</p>

![Downdraft with several running downloads](docs/images/dark.webp)

Downdraft splits files into segments, loads them over several connections at once and picks up where it left off after a
pause, a crash or a restart. It also loads torrents and Usenet, works with cloud services such as TorBox, and can copy finished
files to Proton Drive and others. The island in the title bar tells what is going on, and dialogs grow out of it.

The interface is native: no browser engine, drawn by the graphics card, open in under half a second.

> **Torrents and Usenet are often used for illegal purposes. We clearly reject that.** Downdraft is only a download client. What
> you load with it is your responsibility. Please read the [disclaimer](DISCLAIMER.md); the app asks you to agree to it once.

## Features

**Downloads**
- **Dynamic segmentation** with up to 32 connections per file. Idle connections take over half of the largest remaining
  segment, so all of them stay busy until the end.
- **Adaptive connections**: a download starts with 8 and only takes more while they make it faster. It backs off when the server
  refuses, and remembers what worked for each website. Limits are shared fairly, with a priority per download and limits per
  queue and website.
- **Focus mode** slows things down while you play or work, by hand, when a program fills the screen or one you have named is in
  front, on battery or on a metered connection. A boost lifts the limit for half an hour.
- **Stays out of the way**: downloads from the browser start in the background. A Windows notification says so, and a click on
  it opens the window. Private downloads are never named. Turn notifications off under Settings, General.
- **History and statistics**: search everything that has finished, load it again, see totals per website, type and day, export
  as CSV or JSON.
- **A compact list**, keyboard control throughout, and one view of the jobs in all your cloud accounts.
- **Duplicates** are pointed out before you download them, with the reason and never by deleting anything.
- **Reliable resume**, checked against size, ETag and modification date, and expired links can be replaced.
- **HLS video streams** (`.m3u8`), including AES-128, saved as a single file. Separate audio tracks are joined with FFmpeg,
  subtitles are saved beside the video, and live streams can be recorded.
- **Tags, priorities and profiles**, a backup of your settings (keys only if you give them a password of their own), and safe unpacking that refuses
  archives which would leave their folder or fill the disk.
- **Queues, schedules and speed limits**, batch downloads from lists or ranges such as `file[001-250].zip`.
- **Metadata and logos**: every download shows where it comes from. Logos of well-known sites are included, others can be fetched from
  the site itself if you want that.
- **Statistics for nerds** for every download: speed over its whole life, connections and their ranges, waste, pieces, peers, times.
- **Play while it loads**: running torrents, direct downloads and streams can be watched before they are finished.
- **Rules for each file type**: folder, connections, speed, queue, route, virus scan, what the browser should do and what happens
  afterwards. You can add your own types.

**Torrents and Usenet**
- Magnet links and `.torrent` files with a choice of files. Finished torrents can be **shared**: never, up to a ratio, for some time or
  always, with rules for single sites.
- **Your own trackers**, for all torrents or a single one, and **country flags** for peers, looked up offline.
- **Search** in sources you add yourself: [Prowlarr](https://prowlarr.com) with all its indexers, Torznab and Newznab, RSS feeds or any site
  through CSS selectors. Downdraft comes without any source.
- NZB files with several news servers, backup servers, PAR2 repair and unpacking.

**Videos**
- Paste the address of a page and load its video or music with [yt-dlp](https://github.com/yt-dlp/yt-dlp), in the quality and format
  you want, including playlists and subtitles.

**Cloud services**
- Load torrents, NZB files or file hosts through **TorBox, Real-Debrid, AllDebrid, Premiumize.me, Debrid-Link, Offcloud,
  Deepbrid, put.io or 1fichier**, with your own account.
- Or leave a download in the cloud, at TorBox optionally in AirLock, and fetch it later. You decide for each download or once for all.
- **Play** videos and music from the cloud in a small player or in your own one, without saving them. This follows your VPN, proxy or
  Tor setting as well.
- **Cached only**, if you like: nothing new is downloaded in the cloud. Downdraft asks TorBox, Premiumize.me and Offcloud
  whether they have a torrent already and takes the best one.
- TorBox in full: files, ZIP links, names and tags, AirLock, queue, feeds, converted streams and what is cached already.
- Copy finished files to **Proton Drive, Google Drive, OneDrive, Dropbox, MEGA, Nextcloud, S3, SFTP** and more, 26 kinds in all.
  Files are saved on your PC first.

**Privacy and safety**
- Choose the way for each download, each file type or everything: direct, **bound to your VPN**, through a **proxy**, or through
  **Tor**, which is started only while it is needed. If the way is not available, nothing is sent.
- **Virus scan** with Microsoft Defender for chosen file types or everything, before a file gets its final name. With your own
  free key, **VirusTotal** gives a second opinion.
- Private downloads, HTTPS only, removal of tracking parameters, no referrer, automatic clearing of the list.

**Everyday use**
- **Browser extension** for Firefox and Chrome. It needs no pairing and starts the app by itself, has rules for single
  websites and lets you pick the media of a page.
- The **player** has keyboard shortcuts, speed control, picture in picture and remembers where you were.
- **Updates install themselves** in the background.
- The window is closed completely in the tray, so Downdraft needs only about 10 MB of memory there.
- A setup assistant, dark and light theme, English and German.

| Island | Setup assistant |
| --- | --- |
| ![Open island with running downloads](docs/images/island.webp) | ![First step of the setup assistant](docs/images/setup.webp) |
| **Statistics** | **Search** |
| ![Statistics of a torrent with its peers](docs/images/stats.webp) | ![Results of a search in own sources](docs/images/search.webp) |
| **Cloud account** | **Light theme** |
| ![Files in a cloud account](docs/images/cloud.webp) | ![Light theme](docs/images/light.webp) |

## Install

Get the installer from the [latest release](https://github.com/StrongeGurke/downdraft/releases/latest) and open it. It asks no
questions and starts the app. From then on Downdraft keeps itself up to date. There is also a portable `.exe`, which only tells
you about new versions.

You need Windows 10 or 11. The builds are not code-signed (no free certificate has been granted to this project yet), so SmartScreen may show a warning. You can compare the files with
`SHA256SUMS.txt`. More in [troubleshooting](docs/TROUBLESHOOTING.md) and about [code signing](docs/SIGNING.md).

Then add the [browser extension](docs/EXTENSION.md).

## Speed

80 MB from a server that allows 5 MB/s per connection, measured on one PC over the loopback interface:

| Client | Time |
| --- | --- |
| curl, 1 connection | 20.3 s |
| Downdraft, 1 connection | 20.4 s |
| Downdraft, 8 connections | 2.5 s |
| Downdraft, 16 connections | 1.2 s |

Several connections help when the server or the route limits each one. They cannot exceed the speed of your line.

## Privacy and security

No telemetry, no accounts, no servers of ours. [PRIVACY.md](PRIVACY.md) lists everyone Downdraft talks to, and
[SECURITY.md](SECURITY.md) explains how it is protected and how to report a problem.

## Good to know

- **Torrents over Tor are slow, and the Tor Project advises against it.** Downdraft offers it with a warning and without DHT, UDP
  or incoming connections. A VPN is the better choice.
- Sharing works without an open port: Downdraft contacts the others itself. That reaches fewer people than a program with port
  forwarding.
- The connections to cloud services are tested against simulated servers that follow the official documentation, not with real
  accounts. Please report anything that does not work.
- Usenet downloads and videos from pages can only be played when they are finished, because their parts arrive in no useful order or in
  separate files.
- Live recording does not handle streams with a separate audio track, and they cannot be played before they are finished.
- A route bound to your VPN uses IPv4 only. Servers that have nothing but IPv6 cannot be reached over it; it never goes around
  the VPN instead.
- A click on a notification only works while Downdraft is running.
- Not supported: DRM-protected media, FTP. Only Windows is tested.

## Development

You need [Rust](https://rustup.rs) with the MSVC build tools, and [Node.js](https://nodejs.org) 22 or newer for the installer.

```sh
cargo run -p downdraft                                  # the app
cargo run -p downdraft-ui --example views -- pictures   # every view as a picture, with example data
cargo test --workspace
npm ci && npm run tauri build                           # installer in target/release/bundle/nsis
```

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how the parts fit together. The engine is a separate crate without any
UI and comes with a small command line example:

```sh
cargo run --release -p downdraft-engine --example get -- https://example.org/file.zip .
```

## Credits

- [librqbit](https://github.com/ikatson/rqbit) (Apache-2.0) is the torrent engine. One of its crates is
  [patched](vendor/librqbit-dualstack-sockets/DOWNDRAFT.md) so that it can be bound to a VPN.
- The first feature set and the split between engine, queue and UI were modelled on
  [AB Download Manager](https://github.com/amir1376/ab-download-manager) (Apache-2.0). No code is shared.
- [egui](https://github.com/emilk/egui) (MIT or Apache-2.0) draws the window, [Tauri](https://tauri.app) (MIT or Apache-2.0) takes care of tray and updates.
- [Source Serif 4](https://github.com/adobe-fonts/source-serif) (SIL Open Font License 1.1), [Lucide](https://lucide.dev) (ISC),
  [Simple Icons](https://simpleicons.org) (CC0) and [flag-icons](https://github.com/lipis/flag-icons) (MIT).
- Countries of addresses: NRO Delegated Statistics by [nro.net](https://www.nro.net) (CC BY 4.0), packed by
  [ip-location-db](https://github.com/sapics/ip-location-db).
- Optional helpers, loaded from their publishers on request: Tor, 7-Zip, rclone, Proton Drive CLI, yt-dlp, FFmpeg, Deno.

[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists everything with its licence. Downdraft itself is licensed under the
[Apache License 2.0](LICENSE). It is not affiliated with Internet Download Manager or any of the services named here.
