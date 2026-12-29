<p align="center"><img src="docs/icon.svg" width="96" alt=""></p>
<h1 align="center">Downdraft</h1>
<p align="center">A fast, modern download manager for Windows. Free, open source, written in Rust.</p>

![Downdraft with three running downloads and the details panel](docs/images/dark.webp)

Downdraft splits files into segments, loads them over several connections at once and picks up where it left off after a
pause, a crash or a restart. It also loads torrents and Usenet, works with cloud services such as TorBox, and can copy finished
files to Proton Drive and others. The header shows your throughput as a current, and the accent colour follows the wind-map scale
from calm blue to stormy orange the faster you download.

> **Torrents and Usenet are often used for illegal purposes. We clearly reject that.** Downdraft is only a download client. What
> you load with it is your responsibility. Please read the [disclaimer](DISCLAIMER.md); the app asks you to agree to it once.

## Features

**Downloads**
- **Dynamic segmentation** with up to 32 connections per file. Idle connections take over half of the largest remaining
  segment, so all of them stay busy until the end.
- **Reliable resume**, checked against size, ETag and modification date, and expired links can be replaced.
- **HLS video streams** (`.m3u8`), including AES-128, saved as a single file.
- **Queues, schedules and speed limits**, batch downloads from lists or ranges such as `file[001-250].zip`.
- **Rules for each file type**: folder, connections, speed, queue, route, virus scan, what the browser should do and what happens
  afterwards. You can add your own types.

**Torrents and Usenet**
- Magnet links and `.torrent` files with a choice of files. Sharing ends when the download is finished.
- NZB files with several news servers, backup servers, PAR2 repair and unpacking.

**Cloud services**
- Load torrents, NZB files or file hosts through **TorBox, Real-Debrid, AllDebrid, Premiumize.me, Debrid-Link, Offcloud,
  Deepbrid, put.io or 1fichier**, with your own account.
- Or leave a download in the cloud, at TorBox optionally in AirLock, and fetch it later.
- Copy finished files to **Proton Drive, Google Drive, OneDrive, Dropbox, MEGA, Nextcloud, S3, SFTP** and more, 26 kinds in all.
  Files are saved on your PC first.

**Privacy and safety**
- Choose the way for each download, each file type or everything: direct, **bound to your VPN**, through a **proxy**, or through
  **Tor**, which is started only while it is needed. If the way is not available, nothing is sent.
- **Virus scan** with Microsoft Defender for chosen file types or everything, before a file gets its final name.
- Private downloads, HTTPS only, removal of tracking parameters, no referrer, automatic clearing of the list.

**Everyday use**
- **Browser extension** for Firefox and Chrome. It needs no pairing and starts the app by itself.
- **Updates install themselves** in the background.
- The window is closed completely in the tray, so Downdraft needs only about 12 MB of memory there.
- Dark and light theme, English and German.

| Light theme | Adding a download |
| --- | --- |
| ![Light theme](docs/images/light.webp) | ![Dialog for adding a download](docs/images/add.webp) |

## Install

Get the installer from the [latest release](https://github.com/StrongeGurke/downdraft/releases/latest) and open it. It asks no
questions and starts the app. From then on Downdraft keeps itself up to date. There is also a portable `.exe`, which only tells
you about new versions.

You need Windows 10 or 11. The builds are not code-signed, so SmartScreen may show a warning. You can compare the files with
`SHA256SUMS.txt`.

If you still have version 0.1.0, install this version once by hand. It keeps your list and settings.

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
- The connections to cloud services are tested against simulated servers that follow the official documentation, not with real
  accounts. Please report anything that does not work.
- Not supported: live streams, DRM-protected media, HLS streams with separate audio tracks, FTP, seeding. Only Windows is tested.

## Development

You need [Rust](https://rustup.rs) with the MSVC build tools and [Node.js](https://nodejs.org) 22 or newer.

```sh
npm ci
npm run tauri dev      # the app with hot reload
npm run dev            # only the UI in a browser, with a simulated engine
cargo test --workspace
npm run check
npm run tauri build    # installer in target/release/bundle/nsis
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
- [Source Serif 4](https://github.com/adobe-fonts/source-serif) (SIL Open Font License 1.1) and [Lucide](https://lucide.dev) (ISC).
- Optional helpers, loaded from their publishers on request: Tor, 7-Zip, rclone, Proton Drive CLI.

[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists everything with its licence. Downdraft itself is licensed under the
[Apache License 2.0](LICENSE). It is not affiliated with Internet Download Manager or any of the services named here.
