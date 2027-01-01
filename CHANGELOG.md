# Changelog

Release notes of each version are in [docs/releases](docs/releases).

## Unreleased

### Fixed

- Small text is sharp: Segoe UI is now fitted to whole pixels horizontally too and spaced by its fitted widths.
  This needs a small patch to `epaint` (`vendor/epaint`, marked "Downdraft patch").

## 0.7.0

### Fixed

- Text is sharper at small sizes: Segoe UI and the bundled serif faces now use horizontal and vertical grid-fitting,
  while retaining anti-aliasing. Fractional glyph variants remain disabled.

## 0.6.0

### Changed

- Downloads from the browser, the command line and other programs start in the background. A notification says so, and a click
  on it opens Downdraft; several at once are announced together. "Ask before starting downloads from the browser" is now off,
  also for existing installations that had the old default. When it is on, the question waits instead of opening the window.
- Text is drawn on whole pixels in Segoe UI, which is much sharper at 100 % scaling. Headings keep the serif face, and
  "Serif text" under Appearance brings it back everywhere.
- Settings are grouped, can be searched, and focus mode and storage targets have moved to the speed and cloud pages.
- The add dialog says why a service could not be asked about its cache, and warns before a start that cached-only will refuse.

### Added

- Focus mode can turn itself on while a program of your choice is in front.

### Security

- Numbers in torrent files that do not fit 64 bits are refused.
- Custom request headers, which the app never set itself, are no longer sent; a redirect would have carried them to
  another host.
- GitHub Actions are pinned to commits, builds carry provenance and SBOM attestations.

## 0.5.0

### Added

- Adaptive number of connections, what worked per website, limits per queue and website, priorities with fair shares.
- Focus mode, by hand, in full screen or on battery, and profiles for speed, connections and routes.
- History with search, statistics and export, tags, and reasons for possible duplicates.
- Pages on troubleshooting and on how to set up code signing.
- A compact list, and a visible keyboard focus on every control.
- One overview of the jobs in all cloud accounts.
- A half-hour boost, focus mode on metered connections, free space in the statistics.
- A failed copy to a storage target is tried again.
- Cached-only mode and a cache check across TorBox, Premiumize.me and Offcloud.
- HLS with separate audio and subtitles, recording of live streams.
- Checks before and while unpacking, optional removal of the archive, unpacking again on request.
- Backup and restore, keys and passwords only encrypted with a password of your own, diagnosis of routes, a security overview.
- Extension 0.4.0: rules per website, media list with selection, more context menus.
- Player: keyboard shortcuts, speed, picture in picture, buffering, resume position.
- Player: subtitle files beside a video or chosen by hand, subtitle size and background, choice of the sound track.
- Videos: a filter for long lists, updating yt-dlp on request.

### Security

- Zip files with symbolic links are refused, and unpacked files are marked as downloaded.
- FFmpeg only reads the files it is given and only as media, so no playlist can send it past the chosen route.
- A cache check counts only if the service says it worked.

### Fixed

- Usenet: a backup server could drop out before it was needed, and the download then counted as finished with holes in it.
- A download with a threat in it could stay behind as a `.ddpart` file although the app said it was not kept.
- A failed virus scan is no longer taken for a threat, and contents of an archive that could not be scanned no longer count as
  checked.
- Messages after a threat say what was deleted, what your scanner removed and what is still there.

### Changed

- New installations no longer offer copied links unless you turn that on.
- Private tabs are not searched for media by the extension.
