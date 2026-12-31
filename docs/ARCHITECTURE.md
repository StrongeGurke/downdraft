# Architecture

```
extension/        browser extension (Manifest V3, no build step)
      │  native messaging: the browser starts downdraft.exe as a helper (native.rs)
      │  the helper passes messages on to the running app (bridge.rs) or starts it
src-tauri/        the program in the background: tray, notifications, updates, player window
      │  method calls and an event channel          │  JSON lines over stdin and stdout
crates/engine/    download engine, no UI            crates/ui/   the window, a process of its own
player/           page of the small player window
```

## Engine

`Engine` owns all state behind one mutex. Every change is announced as an `Event`; the UI never polls.

| Module | Task |
| --- | --- |
| `engine.rs` | list, queues, scheduling, starting and stopping jobs, saving |
| `job.rs` | one HTTP download: first request, workers, retries, writing |
| `segments.rs` | which connection loads which bytes |
| `adaptive.rs` | how many connections a download is worth |
| `limiter.rs` | token buckets and fair shares of a limit |
| `hosts.rs` | what has worked for each server |
| `history.rs` | finished downloads and totals, without anything that looks like a credential |
| `duplicates.rs` | whether something has been downloaded before |
| `archive.rs` | checks archives before 7-Zip unpacks them, and watches them while it does |
| `power.rs` | full screen and battery, for focus mode |
| `backup.rs` | settings and queues as a file, credentials only encrypted with a password |
| `hls.rs` | playlists, parallel media segments, AES-128 |
| `torrent/` | torrents with librqbit, one session per download |
| `usenet/` | NZB, NNTP, yEnc, PAR2 and unpacking |
| `providers/` | cloud services that load for you |
| `storage.rs` | copies to cloud storage with rclone or the Proton Drive CLI |
| `net/` | routes: direct, bound to a VPN adapter, proxy, Tor |
| `scan.rs`, `reputation.rs` | Microsoft Defender, VirusTotal |
| `video.rs` | videos from web pages with yt-dlp |
| `stream.rs` | loopback server for playing: cloud files, finished files and downloads that are still running |
| `torrent/seed.rs` | sharing finished torrents, read only |
| `search/` | Prowlarr, Torznab, Newznab, RSS and sites with CSS selectors |
| `trackers.rs` | checks trackers added by the user |
| `geo.rs` | country of an address from a bundled table |
| `logos.rs` | logos of sites that are not included, with a cache |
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

### Connections

A download starts with 8 connections. Every 1.5 seconds `adaptive::Controller` looks at the speed: it adds connections while the
last step brought at least 8 percent, holds otherwise, and steps back when the server answers 429 or 503 or a limit is what holds
the speed. Small files get fewer. `hosts.rs` keeps the best number per website; it is only a hint for where to start. Rules of the
user, the limit of the queue and focus mode come on top, and the global limit is divided by priority among those who can use it.

### Decisions

- **HTTP/1.1 only.** HTTP/2 would put all segments on one TCP connection and cancel out the benefit of segmentation.
- **Schannel instead of a bundled TLS library.** It uses the Windows certificate store and needs no C toolchain.
- **JSON instead of a database.** The state is small, is replaced atomically and stays readable.

## Window

`downdraft.exe --window` draws the window with [egui](https://github.com/emilk/egui) on Direct3D 12. The program in the background starts it and
both exchange one JSON value per line (`crates/ui/src/protocol.rs`): requests and answers with a number, and events of the engine. Closing the window ends its process, so
only a few megabytes stay in memory, and if it ever crashes, downloads go on. `Ask` lists everything the window can ask for, and
`src-tauri/src/commands.rs` answers it.

The window only opens when the user asks for it: the tray, a notification, starting the program again, or a finished queue with
a countdown. Downloads from outside are added by the background program and announced by `notify.rs`; a question they raise
waits in `window.rs` until a window exists, and is kept as a paused download if the program quits first.

- Nothing is drawn while nothing changes. The list only lays out visible rows.
- `island.rs` is the only part that moves, driven by a spring that gives the same result at every frame rate. Dialogs start from its
  position. Values change once per second. Please keep other parts free of transitions.
- `theme.rs` derives every colour from one hue in OKLCH. A test checks the contrast of all of them.
- Glyphs start on whole pixels (no sub-pixel binning). Text uses Segoe UI as installed with Windows, nothing of it is shipped;
  headings use the embedded Source Serif 4, which also stands in where Segoe UI is missing.
- `assets/texts.tsv` holds all texts in English and German. Tests find missing ones, also in every view.
- `demo.rs` fills the window with example data for tests and for the pictures in the README.
- The graphics layer falls back to Windows' software renderer on computers without a suitable graphics card.

The player is the exception. It is a small web window, because WebView2 brings decoders for the usual formats. It exists only while
something is playing.

## Playing while loading

`Engine::play` returns an address on 127.0.0.1. Finished files are served from disk. Torrents load the pieces that are needed next first. HTTP
downloads are served from the parts on disk, and gaps are fetched directly from the server, which needs range support. Streams are
served as they grow. Usenet, yt-dlp and streams with a separate audio track have to finish first.

## Search

A source is Prowlarr, a Torznab or Newznab address, a feed, or a page with CSS selectors. Definitions of Prowlarr's indexers are not
imported: they need its whole engine with logins and templates. Connecting Prowlarr itself brings all of them. Links of results can contain
keys, so the engine keeps them and the window only sees numbers.

## Routes

Every item has one route: its own, that of its file type, or the global one. `net/` turns it into a client that can only use that
way. For torrents an internal gate passes peers and trackers on through the proxy or Tor, UDP trackers and DHT are off there, and
there is never a listening socket. If a route cannot be set up the item fails with `unprotected`; there is no fallback.

Cached-only mode is enforced in `providers/`, right before something would be submitted: only a documented cache check that says
yes lets it through.

## Terms

`Engine::accept_terms` is the only way to record consent. Without it the engine itself refuses torrents and NZB files, also those
meant for a cloud provider.

## Browser link

The browser starts `downdraft.exe` with the extension's id. That process reads one message from stdin and hands it to the app
through a random port on 127.0.0.1. `bridge.json` holds the port and a secret that is new with every start. Before the helper
sends anything, the app has to prove that it knows the secret; requests with an `Origin` or a foreign `Host` are refused.

## Updates

`latest.json` in the newest release points to the installer and its signature. The app downloads it in the background and installs
it when it quits, when you ask for it, or after 10 to 20 idle minutes without a window.

## Releases

The CI builds the installer once, installs it, uses it from Firefox and Chrome and keeps it. A tag on the same commit makes `release.yml` sign and
publish exactly that file, after checking the attestation that names the CI run which built it. The extension has its own version and is only signed again when it has changed.
