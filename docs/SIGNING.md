# Code signing

Downdraft is **not** signed with a Windows code signing (Authenticode) certificate. There is none for this project, and none is
made up: a self-signed certificate would not remove any warning. This page describes how to turn signing on once a certificate or
signing service exists. None of the steps below has been run with a real certificate.

This is separate from the signature of updates, which the release workflow already adds and the app checks.

## SignPath Foundation (free)

[SignPath Foundation](https://signpath.org/terms.html) signs open source projects for free. The certificate names the
foundation as publisher, and every signing has to be approved by hand. The paid alternatives are not used.

### Where Downdraft stands (checked on 31 December 2026)

| Condition | State |
| --- | --- |
| OSI-approved licence for everything, no proprietary parts | Apache-2.0; dependencies are limited by `deny.toml`. It also allows CC0-1.0, which OSI has not approved; a crate that offers nothing else would need a look |
| Own binaries only, built from this repository by GitHub-hosted runners | prepared |
| Released and maintained, functions described on the download page | yes |
| Uninstaller, system changes announced | uninstaller yes; say on the download page that the app registers magnet, torrent and NZB handling and the browser helper |
| Privacy policy | [PRIVACY.md](../PRIVACY.md) |
| Multi-factor sign-in for GitHub and SignPath, roles (authors, reviewers, approvers) | to be done by the owner |
| "A certain verifiable reputation" for programs people download | **likely not met yet**: the repository is days old and has no stars. SignPath decides and may say no |

### Steps for the owner

1. Turn on two-factor sign-in on GitHub. Apply on [signpath.org/apply](https://signpath.org/apply.html).
2. Once accepted, create the project `downdraft` with the signing policy `release-signing`, add the trusted build system
   "GitHub.com", install the SignPath GitHub App for the repository, and use the artifact configuration below.
3. In the repository add the variable `SIGNPATH_ORGANIZATION_ID` and the secret `SIGNPATH_API_TOKEN` (a submitter token).
   From then on the `app` job in [`ci.yml`](../.github/workflows/ci.yml) asks for a signature for every push to `main` whose
   version has no release yet, waits up to an hour for the approval and fails without it.
4. Add the section "Code signing policy" to the README and the release notes, with this sentence: *Free code signing provided by
   [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)*, the team roles and a
   link to the privacy policy. Do not add it before the project has been accepted.

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <zip-file>
    <pe-file path="setup.exe" product-name="Downdraft"><authenticode-sign /></pe-file>
    <pe-file path="portable.exe" product-name="Downdraft"><authenticode-sign /></pe-file>
  </zip-file>
</artifact-configuration>
```

Neither this configuration nor the workflow steps have run against SignPath. The installer and the portable program are
signed; the program **inside** the installer stays unsigned, because signing it needs a second approval between building and
bundling, and the bundler changes the file on the way. That is the next step once signing works at all.

## Other ways

[Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/quickstart) and certificates from a certificate
authority cost money. Tauri can use either through `signCommand`:

## Turning it on

Tauri signs the program and the installer through `bundle.windows.signCommand`, where `%1` is the file
([Tauri's guide](https://v2.tauri.app/distribute/sign/windows/)). [`scripts/signing.example.json`](../scripts/signing.example.json)
shows the form with `signtool` and a certificate from the Windows store. Copy it, fill in the thumbprint and the timestamp server
of your certificate authority, and build with:

```powershell
npm run tauri build -- --config scripts/signing.json
```

A release publishes the file that CI has built from `main`, so the signing has to happen in the `app` job of
[`ci.yml`](../.github/workflows/ci.yml): pass the same `--config` there, only for pushes to `main`, and give the job access to the
key through repository secrets. Never commit a certificate, key or password.

Check the result with:

```powershell
Get-AuthenticodeSignature .\target\release\bundle\nsis\*-setup.exe
```
