// Writes one folder per browser to dist-extension/, because each of them
// complains about the other's manifest entries.
import { execFileSync } from "node:child_process";
import fs from "node:fs";

const out = "dist-extension";
fs.rmSync(out, { recursive: true, force: true });
const manifest = JSON.parse(fs.readFileSync("extension/manifest.json", "utf8"));
const { version } = manifest;

// It has a version of its own, so that Mozilla only has to sign it when it has
// changed. A change without a new version would never reach anybody.
const git = (...a) => execFileSync("git", a, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
const last = git("tag", "--list", "v*", "--sort=-v:refname", "--no-contains", "HEAD").split("\n")[0];
if (last && git("diff", "--name-only", last, "--", "extension")) {
  const old = JSON.parse(git("show", `${last}:extension/manifest.json`)).version;
  if (old === version) throw new Error(`The extension has changed since ${last} and needs a new version`);
}

for (const browser of ["firefox", "chrome"]) {
  fs.cpSync("extension", `${out}/${browser}`, { recursive: true });
  const m = structuredClone(manifest);
  if (browser === "firefox") {
    delete m.background.service_worker;
    delete m.minimum_chrome_version;
    delete m.key;
  } else {
    delete m.background.scripts;
    delete m.browser_specific_settings;
  }
  fs.writeFileSync(`${out}/${browser}/manifest.json`, JSON.stringify(m, null, 2) + "\n");
}

// Firefox asks this file for new versions of the signed extension.
const { id, strict_min_version } = manifest.browser_specific_settings.gecko;
const update_link = `https://github.com/StrongeGurke/downdraft/releases/latest/download/downdraft-firefox.xpi`;
const updates = { addons: { [id]: { updates: [{ version, update_link, applications: { gecko: { strict_min_version } } }] } } };
fs.writeFileSync(`${out}/firefox-updates.json`, JSON.stringify(updates, null, 2) + "\n");
console.log(`Packed ${version}`);
