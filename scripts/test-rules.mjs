// Tests the decisions of the browser extension without a browser.
// Usage: node --test scripts/test-rules.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const context = vm.createContext({ URL });
vm.runInContext(fs.readFileSync(new URL("../extension/rules.js", import.meta.url), "utf8"), context);
const { Rules } = context;
const file = { url: "https://files.example.org/a/setup.zip", referrer: "https://www.site.test/page", size: 5_000_000 };

test("catches by default and respects size and file type", () => {
  assert.equal(Rules.catches(file, {}), true);
  assert.equal(Rules.catches({ ...file, size: 1000 }, {}), false);
  assert.equal(Rules.catches({ ...file, size: -1 }, {}), true);
  assert.equal(Rules.catches(file, { skip: "pdf, .zip" }), false);
  assert.equal(Rules.catches(file, { intercept: false }), false);
});

test("site rules cover subdomains and never wins", () => {
  assert.equal(Rules.catches(file, { sites: ["example.org"] }), false);
  assert.equal(Rules.catches(file, { sites: ["ample.org"] }), true);
  assert.equal(Rules.catches({ ...file, size: 10 }, { intercept: false, always: ["site.test"] }), true);
  assert.equal(Rules.catches(file, { always: ["site.test"], sites: ["files.example.org"] }), false);
  assert.equal(Rules.looksForMedia("https://a.site.test/x", { noMedia: ["site.test"] }), false);
});

test("tells media apart and names it", () => {
  assert.equal(Rules.kind("https://x.test/v/master.m3u8?t=1", ""), "stream");
  assert.equal(Rules.kind("https://x.test/v", "application/vnd.apple.mpegurl"), "stream");
  assert.equal(Rules.kind("https://x.test/a.mp4", "video/mp4"), "video");
  assert.equal(Rules.kind("https://x.test/a.ts", "video/mp2t"), null);
  assert.equal(Rules.kind("https://x.test/a.png", "image/png"), null);
  assert.equal(Rules.mediaKey("https://x.test/a.mp4?id=1&range=0-99"), Rules.mediaKey("https://x.test/a.mp4?id=1&range=100-199"));
  assert.equal(Rules.mediaName("https://x.test/v/master.m3u8", "My: Talk / 1", "stream"), "My  Talk   1.m3u8");
  assert.equal(Rules.mediaName("https://x.test/v/intro.mp4", "Title", "video"), "intro.mp4");
});
