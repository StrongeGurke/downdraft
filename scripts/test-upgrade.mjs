// Upgrades a real installation with real user data and checks that nothing is
// lost. The old version writes the data itself. Changes the current user's
// installation, so it is meant for build servers.
// Usage: node scripts/test-upgrade.mjs <old setup> <new setup> update|manual <new version>
import { execFileSync, spawn } from "node:child_process";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

if (!process.env.CI) throw new Error("Only for build servers.");
const [oldSetup, newSetup, mode, version] = process.argv.slice(2);
const local = process.env.LOCALAPPDATA;
const data = path.join(local, "io.github.strongegurke.downdraft");
const exe = path.join(local, "Downdraft", "downdraft.exe");
const files = path.join(process.env.RUNNER_TEMP, "my files");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = false;
const ok = (good, what, detail = "") => {
  console.log(good ? "ok  " : "FAIL", what, good ? "" : detail);
  failed ||= !good;
};
async function until(check, seconds = 60) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(250)) {
    try {
      if (await check()) return true;
    } catch {}
  }
  return false;
}
const ps = (command, input) => execFileSync("powershell", ["-NoProfile", "-Command", command], { input, encoding: "utf8" }).trim();
const dpapi = (verb, base64) =>
  ps(`Add-Type -AssemblyName System.Security; $b=[Convert]::FromBase64String([Console]::In.ReadToEnd()); [Convert]::ToBase64String([Security.Cryptography.ProtectedData]::${verb}($b,$null,'CurrentUser'))`, base64);
const seal = (value) => dpapi("Protect", Buffer.from(JSON.stringify(value)).toString("base64"));
const open = (sealed) => JSON.parse(Buffer.from(dpapi("Unprotect", sealed), "base64").toString());
const installed = () => ps(`(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Downdraft' -ErrorAction Ignore).DisplayVersion`);
const running = () => ps(`@(Get-Process downdraft -ErrorAction Ignore).Count`) !== "0";
const stop = () => ps(`Get-Process downdraft -ErrorAction Ignore | Stop-Process -Force; Start-Sleep 2`);

// ---- a website with downloads -------------------------------------------------
const bodies = { "/small.zip": crypto.randomBytes(2_000_000), "/large.bin": crypto.randomBytes(100_000_000), "/later.zip": crypto.randomBytes(1000) };
const ranges = [];
let slow = true;
const server = http.createServer((q, r) => {
  const body = bodies[q.url];
  if (!body) return r.writeHead(404).end();
  const m = /bytes=(\d+)-(\d*)/.exec(q.headers.range ?? "");
  const [a, b] = m ? [+m[1], m[2] ? +m[2] + 1 : body.length] : [0, body.length];
  if (q.url === "/large.bin") ranges.push({ at: a, after: !slow });
  r.writeHead(m ? 206 : 200, {
    "Accept-Ranges": "bytes", ETag: '"1"', "Content-Length": b - a,
    ...(m && { "Content-Range": `bytes ${a}-${b - 1}/${body.length}` }),
  });
  let at = a;
  const next = () => {
    if (r.destroyed) return;
    if (at >= b) return r.end();
    r.write(body.subarray(at, (at = Math.min(b, at + 65536))));
    // Slow only while the old version loads, so that it is still busy when replaced.
    slow && q.url === "/large.bin" ? setTimeout(next, 250) : setImmediate(next);
  };
  next();
});
await new Promise((r) => server.listen(48444, "127.0.0.1", r));
const url = (p) => `http://127.0.0.1:48444${p}`;

// ---- the old version ----------------------------------------------------------
execFileSync(oldSetup, ["/S"]);
ok(await until(() => fs.existsSync(exe)), "the old version installs");
const before = installed();
console.log("     installed", before);
stop();

fs.rmSync(data, { recursive: true, force: true });
fs.mkdirSync(data, { recursive: true });
fs.mkdirSync(files, { recursive: true });
const secrets = { "account:acc1": "not-a-real-key-7f3a", "news:s1": "not-a-real-password", "settings.proxyUrl": "socks5://me:hunter2@127.0.0.1:1" };
const main = { id: "main", name: "Main", running: true, maxActive: 3 };
const night = { id: "night", name: "Night shift", running: false, maxActive: 1 };
fs.writeFileSync(
  path.join(data, "state.json"),
  JSON.stringify({
    settings: {
      version: 3, welcomed: true, confirmBrowser: false, notifications: false, language: "de", theme: "light",
      downloadDir: files, maxActive: 5, connections: 6, limitEnabled: false, speedLimit: 1234567,
      accounts: [{ id: "acc1", provider: "torbox", name: "My account", links: false }],
      usenet: { servers: [{ id: "s1", host: "news.example", port: 563, tls: true, username: "reader", connections: 7, enabled: true }] },
      destinations: [{ id: "d1", name: "My drive", kind: "drive", path: "Backups" }],
    },
    queues: [main, night],
    vault: seal(secrets),
  }),
);
const start = () => spawn(exe, ["--hidden"], { stdio: "ignore", detached: true }).unref();
start();
ok(await until(() => fs.existsSync(path.join(data, "bridge.json"))), "the old version starts with the data");

const bridge = JSON.parse(fs.readFileSync(path.join(data, "bridge.json"), "utf8"));
const send = async (download) => {
  const answer = await fetch(`http://127.0.0.1:${bridge.port}/message`, {
    method: "POST",
    headers: { Authorization: `Bearer ${bridge.token}` },
    body: JSON.stringify({ type: "add", caught: true, downloads: [download] }),
  });
  assert.equal(answer.status, 200);
};
await send({ url: url("/small.zip"), fileName: "finished.zip", cookie: "session=abc", username: "u", password: "p" });
await send({ url: url("/large.bin"), fileName: "half.bin", headers: [["X-Token", "keep-me"]] });
await send({ url: url("/later.zip"), fileName: "waiting.zip", queue: "night", cookie: "later=1" });

const read = () => JSON.parse(fs.readFileSync(path.join(data, "state.json"), "utf8"));
const item = (state, name) => state.items.find((i) => i.fileName === name);
ok(
  await until(() => {
    const s = read();
    return s.items.length === 3 && item(s, "finished.zip").status === "completed" && item(s, "half.bin").downloaded > 3_000_000;
  }, 90),
  "the old version has finished one download and is busy with another",
  fs.existsSync(path.join(data, "state.json")) ? fs.readFileSync(path.join(data, "state.json"), "utf8").slice(0, 2000) : "",
);
const old = read();
const oldVault = open(old.vault);
ok(Object.keys(secrets).every((k) => oldVault[k] === secrets[k]), "the old version holds the keys");
const half = item(old, "half.bin");
console.log("     half.bin", half.status, half.downloaded, "of", half.total);

// ---- the upgrade ----------------------------------------------------------------
if (mode === "update") {
  // What the updater does, while the old version is still loading.
  execFileSync(newSetup, ["/S", "/UPDATE", "/R", "/ARGS", "--hidden"], { timeout: 180_000 });
} else {
  // A crash or a shutdown, then a double click on the new installer.
  stop();
  spawn(newSetup, [], { stdio: "ignore", detached: true }).unref();
}
ok(await until(() => installed() === version, 120), `version ${version} is installed`, installed());
slow = false;
ok(await until(running, 60), "the new version runs");
if (mode === "manual") {
  await sleep(5000);
  stop();
  start();
}
const done = await until(() => item(read(), "half.bin")?.status === "completed", 120);
ok(done, "the interrupted download finishes", JSON.stringify(item(read(), "half.bin")));
await sleep(3000);

// ---- nothing may be lost --------------------------------------------------------
const now = read();
/** Everything the old version wrote is still there; new fields may be added. */
function kept(was, is, at, lost) {
  if (was && typeof was === "object") {
    if (!is || typeof is !== "object" || (Array.isArray(was) && was.length !== is.length)) return lost.push(at);
    for (const key of Object.keys(was)) kept(was[key], is[key], `${at}.${key}`, lost);
  } else if (was !== is) lost.push(`${at}: ${JSON.stringify(was)} -> ${JSON.stringify(is)}`);
}
// The format was raised, which must keep a number of connections chosen by hand.
ok(now.settings.version > old.settings.version, "the settings were brought up to date");
ok(now.settings.connections === 6 && now.settings.autoConnections === false, "the chosen number of connections stays fixed");
const { version: _, ...untouched } = old.settings;
for (const [name, was, is] of [["settings", untouched, now.settings], ["queues", old.queues, now.queues]]) {
  const lost = [];
  kept(was, is, name, lost);
  ok(!lost.length, `the ${name} are unchanged`, lost.join("; "));
}
const vault = open(now.vault);
ok(Object.keys(oldVault).every((k) => vault[k] === oldVault[k]), "keys and passwords are still there");
ok(now.items.length === old.items.length, "the list is complete", `${old.items.length} -> ${now.items.length}`);
for (const was of old.items) {
  const is = now.items.find((i) => i.id === was.id);
  const lost = [];
  for (const key of ["url", "fileName", "dir", "queue", "category", "addedAt", "kind"]) kept(was[key], is?.[key], key, lost);
  kept(was.sealed ? open(was.sealed) : null, is?.sealed ? open(is.sealed) : null, "secrets", lost);
  ok(!lost.length, `${was.fileName}: address, place and credentials are unchanged`, lost.join("; "));
}
ok(item(now, "finished.zip").status === "completed", "the finished download stays finished");
ok(item(now, "waiting.zip").status === "queued", "the waiting download stays waiting", item(now, "waiting.zip").status);
const same = (name, body) => {
  const file = path.join(item(now, name).dir, name);
  return fs.existsSync(file) && fs.readFileSync(file).equals(bodies[body]);
};
ok(same("finished.zip", "/small.zip"), "the finished file is untouched");
ok(done && same("half.bin", "/large.bin"), "the interrupted file is complete and correct");
const resumed = ranges.filter((r) => r.after && r.at > 0).length;
ok(resumed > 0, "it continued where it was instead of starting over", JSON.stringify(ranges.slice(-10)));
ok(!fs.existsSync(path.join(data, "state.corrupt.json")), "the data was never taken for damaged");

stop();
server.close();
process.exit(failed ? 1 : 0);
