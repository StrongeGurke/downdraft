# Security

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/StrongeGurke/downdraft/security/advisories/new), not in a public issue. Only the
latest version receives fixes, and Downdraft installs it by itself.

## How Downdraft protects you

- **Updates** are signed with a key that is not stored in the repository. The app checks the signature and the version before it
  installs anything.
- **Downloads** carry the mark of the web, are scanned by Microsoft Defender before they get their final name, and programs that
  pretend to be documents trigger a warning.
- **Names from the internet** (servers, torrents, NZB files, archives) can never lead out of the download folder.
- **Credentials** are encrypted with DPAPI, are not readable by the interface, and are not sent to another host after a redirect.
- **VPN, proxy and Tor** are enforced inside of the engine. If the chosen way is missing, nothing is sent.
- **Browser link**: browsers only let the Downdraft extension start the helper. The helper and the app prove to each other that
  they know a random secret which changes with every start.
- **Helper programs** have to match a checksum that is built into Downdraft. yt-dlp is the exception after that: it has to follow the
  sites, so it updates itself from its own releases and checks their checksums.
- **Playing from the cloud** goes through a small server that only this PC can reach. Its addresses are random and contain no keys.

The installer is not signed with a Windows code signing certificate, so SmartScreen may warn you. Compare it with
`SHA256SUMS.txt` from the release if you want to be sure.
