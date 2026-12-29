# Architecture

```
extension/        browser extension (Manifest V3, no build step)
      │  HTTP on 127.0.0.1 with a pairing token
src-tauri/        desktop shell: window, tray, notifications, bridge.rs for the extension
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

## Bridge

`bridge.rs` accepts `GET /v1/ping` and `POST /v1/add`. It checks `Host` (DNS rebinding), `Origin` (web pages) and the token in
constant time, and sends no CORS headers.
