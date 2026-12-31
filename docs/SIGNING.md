# Code signing

Downdraft is **not** signed with a Windows code signing (Authenticode) certificate. There is none for this project, and none is
made up: a self-signed certificate would not remove any warning. This page describes how to turn signing on once a certificate or
signing service exists. None of the steps below has been run with a real certificate.

This is separate from the signature of updates, which the release workflow already adds and the app checks.

## Code signing policy

**Status: not in effect.** The project has not been accepted by SignPath Foundation. The text below describes how
signing will work if an application is accepted.

Free code signing provided by SignPath.io, certificate by SignPath Foundation

| Role | Who |
| --- | --- |
| Committers and reviewers | [StrongeGurke](https://github.com/StrongeGurke) |
| Approvers | [StrongeGurke](https://github.com/StrongeGurke) |

Changes by anyone else are reviewed before they are merged. Every signing request is approved by hand. Only files
built from this repository on GitHub-hosted runners are signed; helper programs that Downdraft downloads are not.
Whom the program talks to is listed in [PRIVACY.md](../PRIVACY.md).

The workflows do not submit anything to SignPath yet. SignPath signs a finished upload, while Tauri changes the
program as it bundles it and expects a local signing command. The program, the installer and the updater signature
have to be produced in the right order, and that can only be built and tried with a SignPath project that exists.

## Ways to get a signature

- [SignPath Foundation](https://signpath.org/terms) signs open source projects for free if they meet its conditions. The
  certificate names the foundation as publisher, and every signing has to be approved.
- [Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/quickstart) is a paid service by Microsoft. Who may
  use it depends on country and kind of account; check before planning with it.
- A code signing certificate from a certificate authority. The keys live on a token or in a cloud vault.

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
