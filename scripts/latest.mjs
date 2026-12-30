// Prints the file that the updater looks at.
// Usage: node scripts/latest.mjs <signature of the installer> <tag>
import fs from "node:fs";

const [file, tag] = process.argv.slice(2);
const signature = fs.readFileSync(file, "utf8").trim();
const url = `https://github.com/StrongeGurke/downdraft/releases/download/${tag}/Downdraft-${tag}-setup.exe`;
const notes = fs.readFileSync(`docs/releases/${tag}.md`, "utf8");
console.log(JSON.stringify({ version: tag.slice(1), notes, pub_date: new Date().toISOString(), platforms: { "windows-x86_64": { signature, url } } }, null, 2));
