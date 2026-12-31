# Security

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/StrongeGurke/downdraft/security/advisories/new), not in a public issue. Only the
latest version receives fixes, and Downdraft installs it by itself.

## How Downdraft protects you

- **Updates** are signed with a key that is not stored in the repository. The app checks the signature and the version before it
  installs anything.
- **Downloads** carry the mark of the web, are scanned by Microsoft Defender before they get their final name, and programs that
  pretend to be documents trigger a warning. A file in which Defender names a threat is deleted unless Defender has taken it
  already; if neither works, the app says that it is still there. A scan that fails is shown as "could not be scanned", never as
  clean and never as a threat, and the file is kept.
- **Names from the internet** (servers, torrents, NZB files, archives) can never lead out of the download folder.
- **Archives** are listed before they are unpacked. Paths that leave the folder, links, too many or too large files and
  suspicious compression are refused, the disk is watched while unpacking, and the result is scanned again.
  After a threat there, the unpacked files are deleted and the archive stays, which the app says.
- **Backups** carry keys and passwords only if asked to, encrypted with AES-256-GCM under a key that PBKDF2-SHA-256 derives
  from a password of at least 10 characters (600,000 rounds, both done by Windows). Whoever has such a file can try passwords
  against it at leisure, so a long one matters. Restoring shows what changes and saves the current state first.
- **Cached only** is checked by the engine right before something is handed to a cloud service.
- **Credentials** are encrypted with DPAPI, are not readable by the interface, and are not sent to another host after a redirect.
- **VPN, proxy and Tor** are enforced inside of the engine. If the chosen way is missing, nothing is sent. The VPN route binds
  IPv4 sockets to the adapter and asks DNS through it; IPv6 is not used there, so nothing can leave beside the tunnel.
- **Parsers** of torrent and NZB files, playlists, DNS and feed answers are tested with thousands of damaged inputs.
- **Releases**: the files are those the CI has tested, with provenance and an SBOM attested by GitHub. Check a download with
  `gh attestation verify <file> --repo StrongeGurke/downdraft` (from the first release after 0.5.0).
- **Browser link**: browsers only let the Downdraft extension start the helper. The helper and the app prove to each other that
  they know a random secret which changes with every start.
- **Helper programs** have to match a checksum that is built into Downdraft. yt-dlp is the exception after that: it has to follow the
  sites, so it updates itself from its own releases and checks their checksums.
- **The window** is a process of its own. It talks to the program over pipes that nobody else can open, and it learns the names of stored keys
  but never their values.
- **Search sources** get their key in a header where possible and never in plain text outside of your home network. Result links can
  contain keys, so they stay in the engine. Answers have a size limit and only lead to web addresses, magnet links or files.
- **Your input** is checked before it is stored: tracker addresses, sources and selectors.
- **Playing** goes through a small server that only this PC can reach. Its addresses are random and contain no keys.

The installer is not signed with a Windows code signing certificate, so SmartScreen may warn you. Compare it with
`SHA256SUMS.txt` from the release if you want to be sure.
