<p align="center"><img src="docs/icon.svg" width="96" alt=""></p>
<h1 align="center">Downdraft</h1>
<p align="center">A fast, modern download manager for Windows. Free, open source, written in Rust.</p>

![Downdraft with three running downloads and the details panel](docs/images/dark.webp)

Downdraft splits files into segments, loads them over several connections at once and picks up where it left off after a
pause, a crash or a restart. The header shows your throughput as a current, and the accent colour follows the wind-map
scale from calm blue to stormy orange the faster you download.

## Features

- **Dynamic segmentation** with up to 32 connections per file. Idle connections take over half of the largest remaining
  segment, so all of them stay busy until the end.
- **Reliable resume**, checked against size, ETag and modification date. Dropped connections are retried with increasing
  delays, and servers that allow fewer connections are respected.
- **Browser extension** for Chrome, Edge and Firefox: catches downloads, finds media on the page, grabs all file links.
- **HLS video streams** (`.m3u8`), including AES-128, saved as a single file.
- **Queues and schedules**: run at night, limit parallel downloads, then sleep, quit or shut down.
- **Speed limits** overall and per download, adjustable while running.
- **Batch downloads** from pasted lists or ranges such as `file[001-250].zip`.
- **Expired links** can be replaced without losing what is already on disk.
- Sorting into folders by file type, checksums (MD5, SHA-256), HTTP authentication, HTTP and SOCKS proxies, clipboard
  watching, drag and drop, tray icon, taskbar progress, notifications.
- Light and dark theme, English and German.

| Light theme | Adding a download |
| --- | --- |
| ![Light theme](docs/images/light.webp) | ![Dialog for adding a download](docs/images/add.webp) |

## Install

Get the installer or the portable `.exe` from the [latest release](https://github.com/StrongeGurke/downdraft/releases/latest).
Downdraft needs Windows 10 or 11 with the WebView2 runtime, which Windows 11 includes. The installer adds it if necessary.

The builds are not code-signed, so SmartScreen may show a warning. You can compare the files with `SHA256SUMS.txt`.

### Browser extension

1. Download `downdraft-extension.zip` from the release and extract it.
2. Chrome and Edge: open `chrome://extensions`, turn on developer mode, choose **Load unpacked** and select the folder.
   Firefox: open `about:debugging`, choose **This Firefox**, **Load Temporary Add-on** and select `manifest.json`.
   Firefox removes it again on restart because the extension is not signed.
3. In Downdraft, open **Settings, Browser** and copy the pairing code into the options of the extension.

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

- No telemetry, no accounts, no update checks. Downdraft only contacts the servers you download from.
- Passwords and cookies are encrypted with your Windows account (DPAPI) and never sent to a different host after a redirect.
- The extension passes a download's cookies to the app on `127.0.0.1` so that downloads behind a login work. The app accepts
  requests only with the pairing code and rejects web pages.
- Finished files carry the mark of the web, so SmartScreen and Office treat them like any other download.

## Not supported

Live streams, DRM-protected media, HLS streams with separate audio tracks, FTP and BitTorrent. Only Windows is tested.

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

The feature set and the split between engine, queue and UI are modelled on
[AB Download Manager](https://github.com/amir1376/ab-download-manager) (Apache-2.0). Downdraft is an independent
implementation and shares no code with it. The interface uses the [Archivo](https://github.com/Omnibus-Type/Archivo) typeface
(SIL Open Font License 1.1).

Licensed under the [Apache License 2.0](LICENSE). Internet Download Manager is a trademark of its owner; this project is not
affiliated with it.
