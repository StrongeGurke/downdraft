// What the browser tests share: a website with downloads and a few helpers.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function until(check, ms = 15_000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) if (await check()) return true;
  return false;
}
export let failed = false;
export const ok = (good, what) => {
  console.log(good ? "ok  " : "FAIL", what);
  failed ||= !good;
};

// ---- a website with downloads ----------------------------------------------
export const body = crypto.randomBytes(3_000_000);
export const seen = [];
export const server = http.createServer((q, r) => {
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

/** Ends the app and also the copy that a browser has started. */
export function endApps(app, exe) {
  app.kill();
  const mine = `Get-CimInstance Win32_Process -Filter "Name='${path.basename(exe)}'" | Where-Object ExecutablePath -eq '${exe}' | ForEach-Object { Stop-Process -Id $_.ProcessId }`;
  if (process.platform === "win32") execFileSync("powershell", ["-NoProfile", "-Command", mine]);
}
export const same = (file) => fs.existsSync(file) && fs.readFileSync(file).equals(body);
