# Architecture

```
extension/        browser extension (Manifest V3, no build step)
      │  native messaging: the browser starts downdraft.exe as a helper (native.rs)
      │  the helper passes messages on to the running app (bridge.rs) or starts it
src-tauri/        desktop shell: window, tray, notifications, updates
      │  method calls and an event channel
crates/engine/    download engine, no UI dependencies
src/              Svelte 5 interface, talks to the shell through src/lib/api.ts
```

## Engine

`Engine` owns all state behind one mutex. Every change is announced as an `Event`; the UI never polls.

| Module | Task |
| --- | --- |
| `engine.rs` | list, queues, scheduling, starting and stopping jobs, saving |
| `job.rs` | one HTTP download: first request, workers, retries, writing |
| `segments.rs` | which connection loads which bytes |
| `hls.rs` | playlists, parallel media segments, AES-128 |
| `torrent/` | torrents with librqbit, one session per download |
| `usenet/` | NZB, NNTP, yEnc, PAR2 and unpacking |
| `providers/` | cloud services that load for you |
| `storage.rs` | copies to cloud storage with rclone or the Proton Drive CLI |
| `net/` | routes: direct, bound to a VPN adapter, proxy, Tor |
| `scan.rs`, `reputation.rs` | Microsoft Defender, VirusTotal |
| `video.rs` | videos from web pages with yt-dlp |
| `stream.rs` | loopback server for playing cloud files along the chosen route |
| `torrent/seed.rs` | sharing finished torrents, read only |
| `components.rs` | optional helper programs with pinned checksums |
| `bundle.rs` | downloads that consist of several files |
| `http.rs` | client, requests, reading response headers |
| `file.rs` | sparse files, safe names, checksums |
| `store.rs`, `secret.rs` | atomic JSON file, DPAPI for credentials |

### How a download runs

1. The first request asks for `bytes=0-`. Its answer reveals size, name and range support, and its body is already used as
   the first segment, so nothing is requested twice.
2. The partial file `name.ddpart` is created as a sparse file. Otherwise NTFS would fill everything before the first write near
   the end with zeros.
3. Each worker claims a segment. An abandoned one comes first, otherwise the second half of the largest one is split off,
   as long as both halves keep 512 KiB.
4. Data is written in blocks of 256 KiB. A segment's position moves only after the write, so saved positions never promise
   data that is not there.
5. If a worker fails, it hands back its segment. It leaves only while others are still running; the last one keeps trying until
   its retries run out.
6. Once all segments are complete the checksum is verified and the file is renamed.

On resume the first request carries `If-Range`. If the server sends anything but the expected range, the download stops with
the error `changed` instead of mixing two versions.

### Decisions

- **HTTP/1.1 only.** HTTP/2 would put all segments on one TCP connection and cancel out the benefit of segmentation.
- **Schannel instead of a bundled TLS library.** It uses the Windows certificate store and needs no C toolchain.
- **JSON instead of a database.** The state is small, is replaced atomically and stays readable.

## Interface

- The list renders only visible rows and positions them with `transform`, so reordering animates cheaply.
- The current in the header is drawn on a canvas and stops completely when nothing is loading.
- `--hue` is the only value that changes with the accent colour; every tint derives from it in OKLCH.

## Routes

Every item has one route: its own, that of its file type, or the global one. `net/` turns it into a client that can only use that
way. For torrents an internal gate passes peers and trackers on through the proxy or Tor, UDP trackers and DHT are off there, and
there is never a listening socket. If a route cannot be set up the item fails with `unprotected`; there is no fallback.

## Terms

`Engine::accept_terms` is the only way to record consent. Without it the engine itself refuses torrents and NZB files, also those
meant for a cloud provider.

## Window

The window exists only while it is visible. Closing it ends WebView2 completely, and events for the page are kept until there is
one again.

## Island

`Island.svelte` is the only part of the page that moves. It is a popover that changes its own size, so nothing else is laid out again, and
dialogs start from its position (`motion.ts`). Values change once per second. Please keep other parts free of transitions.

## Browser link

The browser starts `downdraft.exe` with the extension's id. That process reads one message from stdin and hands it to the app
through a random port on 127.0.0.1. `bridge.json` holds the port and a secret that is new with every start. Before the helper
sends anything, the app has to prove that it knows the secret; requests with an `Origin` or a foreign `Host` are refused.

## Updates

`latest.json` in the newest release points to the installer and its signature. The app downloads it in the background and installs
it when it quits, when you ask for it, or after 10 to 20 idle minutes without a window.
