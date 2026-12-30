// Tests the extension in a real Chrome together with the installed app.
// Usage: node scripts/test-chromium.mjs <chrome> <downdraft> <extension folder> <existing work folder>
//
// Chrome no longer takes `--load-extension`, so the extension is loaded over
// the debugging pipe, which needs no port and nothing to install.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { body, endApps, failed, ok, same, seen, server, sleep, until } from "./browser-test.mjs";

const [chrome, exe, extension, work] = process.argv.slice(2).map((p) => path.resolve(p));
const root = fs.mkdtempSync(path.join(work, "chrome-"));
const dirs = Object.fromEntries(["data", "profile", "app", "browser"].map((n) => [n, path.join(root, n)]));
for (const d of Object.values(dirs)) fs.mkdirSync(d);

const env = { ...process.env, DOWNDRAFT_DATA: dirs.data };
const settings = { downloadDir: dirs.app, confirmBrowser: false, scan: "off", welcomed: true, notifications: false };
fs.writeFileSync(path.join(dirs.data, "state.json"), JSON.stringify({ settings }));
const runApp = () => spawn(exe, ["--hidden"], { env, stdio: "ignore" });
let app = runApp();
ok(await until(() => fs.existsSync(path.join(dirs.data, "bridge.json"))), "the app is ready");

fs.mkdirSync(path.join(dirs.profile, "Default"));
fs.writeFileSync(
  path.join(dirs.profile, "Default", "Preferences"),
  JSON.stringify({ download: { default_directory: dirs.browser, prompt_for_download: false }, safebrowsing: { enabled: false } }),
);
const browser = spawn(
  chrome,
  [`--user-data-dir=${dirs.profile}`, "--remote-debugging-pipe", "--enable-unsafe-extension-debugging",
    "--no-first-run", "--no-default-browser-check", "--disable-background-networking", "about:blank"],
  { env, stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] },
);
// Messages in both directions end with a zero byte.
const waiting = new Map();
let id = 0;
let buffer = "";
browser.stdio[4].setEncoding("utf8");
browser.stdio[4].on("data", (chunk) => {
  const parts = (buffer + chunk).split("\0");
  buffer = parts.pop();
  for (const part of parts) {
    const m = JSON.parse(part);
    waiting.get(m.id)?.(m);
  }
});
async function call(method, params = {}, sessionId) {
  const m = await new Promise((done, late) => {
    const timer = setTimeout(late, 30_000, new Error(`${method}: no answer`));
    waiting.set(++id, (m) => (clearTimeout(timer), done(m)));
    browser.stdio[3].write(JSON.stringify({ id, method, params, sessionId }) + "\0");
  });
  if (m.error) throw new Error(`${method}: ${m.error.message}`);
  return m.result;
}
async function click(element) {
  const { targetId } = await call("Target.createTarget", { url: "http://127.0.0.1:48333/" });
  const { sessionId } = await call("Target.attachToTarget", { targetId, flatten: true });
  await until(async () => {
    const { result } = await call("Runtime.evaluate", { expression: `!!document.getElementById("${element}")` }, sessionId);
    return result.value === true;
  });
  await call("Runtime.evaluate", { expression: `document.getElementById("${element}").click()`, userGesture: true }, sessionId);
}

try {
  const { id: extensionId } = await call("Extensions.loadUnpacked", { path: extension });
  ok(extensionId?.length === 32, "the extension installs");
  await sleep(2000);

  await click("big");
  ok(await until(() => same(path.join(dirs.app, "big.zip")), 30_000), "a download goes to the app, with its cookie");
  await sleep(1000);
  ok(!fs.readdirSync(dirs.browser).some((f) => f.startsWith("big")), "and leaves nothing behind in the browser");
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
} catch (e) {
  ok(false, e.stack);
} finally {
  console.log("app:", fs.readdirSync(dirs.app), "browser:", fs.readdirSync(dirs.browser), "size:", body.length);
  await call("Browser.close").catch(() => {});
  await until(() => browser.exitCode !== null, 5000);
  browser.kill();
  endApps(app, exe);
  server.close();
  process.exit(failed ? 1 : 0);
}
