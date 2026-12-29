// Writes one folder per browser to dist-extension/, because each of them
// complains about the other's manifest entries.
import fs from "node:fs";

const out = "dist-extension";
fs.rmSync(out, { recursive: true, force: true });
const manifest = JSON.parse(fs.readFileSync("extension/manifest.json", "utf8"));
const { version } = JSON.parse(fs.readFileSync("package.json", "utf8"));
if (manifest.version !== version) throw new Error(`The extension is ${manifest.version}, the app ${version}`);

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
const update_link = `https://github.com/StrongeGurke/downdraft/releases/download/v${version}/downdraft-firefox.xpi`;
const updates = { addons: { [id]: { updates: [{ version, update_link, applications: { gecko: { strict_min_version } } }] } } };
fs.writeFileSync(`${out}/firefox-updates.json`, JSON.stringify(updates, null, 2) + "\n");
console.log(`Packed ${version}`);
