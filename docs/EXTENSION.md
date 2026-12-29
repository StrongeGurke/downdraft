# Browser extension

The extension catches downloads in the browser, finds video and audio on the current page and loads all file links of a page. It
talks to Downdraft directly, so there is no code to copy and no port to open. If Downdraft is not running, it is started.

Install Downdraft and start it once before you add the extension.

## Firefox

Open [downdraft-firefox.xpi](https://github.com/StrongeGurke/downdraft/releases/latest/download/downdraft-firefox.xpi) in Firefox
and choose **Add**. The extension is signed by Mozilla, stays installed after a restart and updates itself.

If that link leads nowhere, the current release does not contain a signed extension yet. Until then you can only try it out:
download `downdraft-extension-firefox.zip`, open `about:debugging`, choose **This Firefox**, **Load Temporary Add-on** and select
the file. Firefox removes unsigned extensions when it is closed. That is a rule of Firefox and cannot be changed by Downdraft.

## Chrome

1. Download `downdraft-extension-chrome.zip` from the [latest release](https://github.com/StrongeGurke/downdraft/releases/latest)
   and extract it to a folder that you keep.
2. Open `chrome://extensions` and turn on **Developer mode**.
3. Choose **Load unpacked** and select the folder. The extension stays installed after a restart.

Other browsers are not supported.

## If something does not work

- **App not found**: start Downdraft once and check that **Settings, Browser** is turned on.
- **Allow access to websites**: press the button in the extension's popup. Without that permission it cannot see downloads.
- Files below 512 KB and answers to web forms are left to the browser. You can change the size in the extension's options.

## For maintainers: signing

Mozilla signs extensions for free, but only with an account:

1. Sign in at [addons.mozilla.org](https://addons.mozilla.org/developers/) and accept the distribution agreement.
2. Create credentials at [addons.mozilla.org/developers/addon/api/key](https://addons.mozilla.org/developers/addon/api/key/).
3. Store them as repository secrets `AMO_ISSUER` and `AMO_SECRET` (`gh secret set AMO_ISSUER`, `gh secret set AMO_SECRET`).
4. Run `gh workflow run extension.yml -f tag=v0.2.0`. Later releases do this on their own.
