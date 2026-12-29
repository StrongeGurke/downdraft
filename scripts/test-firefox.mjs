// Tests the extension in a real Firefox together with the real app.
// Usage: node scripts/test-firefox.mjs <firefox> <downdraft> <extension folder or xpi> <existing work folder>
import { execFileSync, spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const [firefox, exe, extension, work] = process.argv.slice(2).map((p) => path.resolve(p));
const root = fs.mkdtempSync(path.join(work, "firefox-"));
const dirs = Object.fromEntries(["data", "profile", "app", "browser"].map((n) => [n, path.join(root, n)]));
for (const d of Object.values(dirs)) fs.mkdirSync(d);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(check, ms = 15_000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) if (await check()) return true;
  return false;
}
let failed = false;
const ok = (good, what) => {
  console.log(good ? "ok  " : "FAIL", what);
  failed ||= !good;
};

// ---- a website with downloads ----------------------------------------------
const body = crypto.randomBytes(3_000_000);
const seen = [];
const server = http.createServer((q, r) => {
  const url = new URL(q.url, "http://127.0.0.1:48333");
  seen.push({ path: url.pathname, method: q.method, cookie: q.headers.cookie ?? "", referer: q.headers.referer ?? "" });
  if (url.pathname === "/") {
    r.writeHead(200, { "Content-Type": "text/html", "Set-Cookie": "session=open-sesame" });
    return r.end(`<a id="big" href="/big.zip">a</a><a id="small" href="/small.zip">b</a><form method="post" action="/form.zip"><button id="form">c</button></form>`);
  }
  const data = url.pathname === "/small.zip" ? body.subarray(0, 50_000) : body;
  if (url.pathname === "/big.zip" && !/session=open-sesame/.test(q.headers.cookie ?? "")) return r.writeHead(403).end();
  const m = /bytes=(\d+)-(\d*)/.exec(q.headers.range ?? "");
  const [a, b] = m ? [+m[1], m[2] ? +m[2] + 1 : data.length] : [0, data.length];
  r.writeHead(m ? 206 : 200, {
    "Content-Type": "application/zip", "Content-Disposition": "attachment", "Accept-Ranges": "bytes", ETag: '"1"', "Content-Length": b - a,
    ...(m && { "Content-Range": `bytes ${a}-${b - 1}/${data.length}` }),
  });
  // Slow enough that the browser is still busy when the extension steps in.
  let at = a;
  const next = () => {
    if (r.destroyed) return;
    if (at >= b) return r.end();
    r.write(data.subarray(at, (at = Math.min(b, at + 150_000))));
    setTimeout(next, 40);
  };
  next();
});
await new Promise((r) => server.listen(48333, "127.0.0.1", r));

// ---- the app, once, so that it registers itself with the browser -------------
const env = { ...process.env, DOWNDRAFT_DATA: dirs.data };
const settings = { downloadDir: dirs.app, confirmBrowser: false, scan: "off", welcomed: true, notifications: false };
fs.writeFileSync(path.join(dirs.data, "state.json"), JSON.stringify({ settings }));
const runApp = () => spawn(exe, ["--hidden"], { env, stdio: "ignore" });
let app = runApp();
ok(await until(() => fs.existsSync(path.join(dirs.data, "bridge.json"))), "the app is ready");

// ---- the browser -------------------------------------------------------------
fs.writeFileSync(
  path.join(dirs.profile, "user.js"),
  Object.entries({
    "browser.download.folderList": 2, "browser.download.dir": dirs.browser, "browser.download.useDownloadDir": true,
    "browser.download.alwaysOpenPanel": false, "browser.shell.checkDefaultBrowser": false, "datareporting.policy.dataSubmissionEnabled": false,
    "app.update.enabled": false, "remote.active-protocols": 1,
  }).map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});\n`).join(""),
);
let browser, call;
async function openBrowser() {
  browser = spawn(firefox, ["--headless", "--no-remote", "--profile", dirs.profile, "--remote-debugging-port", "9333"], { env, stdio: "ignore" });
  let socket;
  await until(async () => {
    const s = new WebSocket("ws://127.0.0.1:9333/session");
    return new Promise((done) => {
      s.onopen = () => done((socket = s));
      s.onerror = () => done(false);
    });
  }, 40_000);
  const waiting = new Map();
  let id = 0;
  socket.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    waiting.get(m.id)?.(m);
  };
  call = async (method, params = {}) => {
    const m = await new Promise((done) => {
      waiting.set(++id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (m.error) throw new Error(`${method}: ${m.message}`);
    return m.result;
  };
  await call("session.new", { capabilities: {} });
}
async function click(id) {
  const { contexts } = await call("browsingContext.getTree");
  const { context } = contexts.at(-1);
  await call("browsingContext.navigate", { context, url: "http://127.0.0.1:48333/", wait: "complete" });
  await call("script.evaluate", { expression: `document.getElementById("${id}").click()`, target: { context }, awaitPromise: false, userActivation: true });
}
/** Also ends the copy that Firefox has started. */
function endApps() {
  app.kill();
  const mine = `Get-CimInstance Win32_Process -Filter "Name='${path.basename(exe)}'" | Where-Object ExecutablePath -eq '${exe}' | ForEach-Object { Stop-Process -Id $_.ProcessId }`;
  if (process.platform === "win32") execFileSync("powershell", ["-NoProfile", "-Command", mine]);
}
const same = (file) => fs.existsSync(file) && fs.readFileSync(file).equals(body);

try {
  await openBrowser();
  const packed = extension.endsWith(".xpi");
  const { extension: id } = await call("webExtension.install", { extensionData: packed ? { type: "archivePath", path: extension } : { type: "path", path: extension }, "moz:permanent": packed });
  ok(id === "downdraft@strongegurke.github.io", "the extension installs");
  await sleep(1500);

  await click("big");
  ok(await until(() => same(path.join(dirs.app, "big.zip"))), "a download goes to the app, with its cookie");
  await sleep(500);
  ok(!fs.readdirSync(dirs.browser).length, "and leaves nothing behind in the browser");
  ok(seen.some((s) => s.path === "/big.zip" && s.referer.startsWith("http://127.0.0.1")), "the app names the page it came from");

  await click("small");
  ok(await until(() => fs.existsSync(path.join(dirs.browser, "small.zip"))), "small files stay in the browser");
  await click("form");
  ok(await until(() => same(path.join(dirs.browser, "form.zip"))), "answers to forms stay in the browser and are complete");
  ok(!fs.existsSync(path.join(dirs.app, "form.zip")), "and are not requested twice");

  app.kill();
  await sleep(1000);
  await click("big");
  ok(await until(() => same(path.join(dirs.app, "big (1).zip")), 30_000), "a closed app is started by the browser");

  if (packed) {
    await call("browser.close").catch(() => {});
    await until(() => browser.exitCode !== null);
    await openBrowser();
    await sleep(2000);
    await click("big");
    ok(await until(() => same(path.join(dirs.app, "big (2).zip")), 30_000), "the extension survives a restart of Firefox");
  }
} catch (e) {
  ok(false, e.stack);
} finally {
  console.log("app:", fs.readdirSync(dirs.app), "browser:", fs.readdirSync(dirs.browser));
  await call?.("browser.close").catch(() => {});
  await until(() => browser?.exitCode !== null, 5000);
  browser?.kill();
  endApps();
  server.close();
  process.exit(failed ? 1 : 0);
}
