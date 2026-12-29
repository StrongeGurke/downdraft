// Works as a Chrome service worker and as a Firefox event page. Data only ever
// goes to the Downdraft app on this computer, which the browser itself starts
// as a helper program ("native messaging").

const HOST = "io.github.strongegurke.downdraft";
const DEFAULTS = { intercept: true, minSize: 512, skip: "", sites: [] };
const FILES =
  /\.(mp4|mkv|webm|avi|mov|wmv|m4v|mp3|flac|wav|aac|ogg|m4a|opus|pdf|docx?|xlsx?|pptx?|epub|zip|rar|7z|tar|gz|bz2|xz|zst|tgz|iso|img|exe|msi|msix|apk|dmg|deb|rpm|appimage|m3u8|torrent|nzb)$/i;
const MAX_MEDIA = 30;

const settings = () => chrome.storage.local.get(DEFAULTS);
const words = (text) => text.toLowerCase().split(/[\s,.]+/).filter(Boolean);

/** One question to the app. Never waits forever and never fails. */
async function tell(message, patience = 25_000) {
  let timer;
  const late = new Promise((done) => (timer = setTimeout(done, patience, null)));
  const answer = await Promise.race([chrome.runtime.sendNativeMessage(HOST, message).catch(() => null), late]);
  clearTimeout(timer);
  return answer;
}

async function status() {
  const answer = await tell({ type: "status" }, 5000);
  return !answer?.ok ? "missing" : answer.idle ? "idle" : "connected";
}

/** Adds what the server needs to accept the request a second time. */
async function describe(url, { referer, fileName, storeId } = {}) {
  const cookies = !/^https?:/.test(url) ? [] : await chrome.cookies.getAll({ url, ...(storeId && { storeId }) }).catch(() => []);
  return {
    url,
    referer: /^https?:/.test(referer ?? "") ? referer : null,
    userAgent: navigator.userAgent,
    fileName: fileName || null,
    cookie: cookies.map((c) => `${c.name}=${c.value}`).join("; "),
  };
}

/** True if the app has taken over. */
async function send(urls, context, caught = false) {
  const downloads = await Promise.all(urls.map((url) => describe(url, context)));
  const answer = await tell({ type: "add", downloads, caught });
  return !!answer?.ok && answer.taken !== false;
}

// ---- catching browser downloads --------------------------------------------

const PAGES = { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "sub_frame", "other"] };

/** Remembers something about an address for as long as a download may need. */
function remember(map, url, value) {
  map.set(url, value);
  setTimeout(() => map.delete(url), 60_000);
}

// A file that answers a form can only be fetched once, by the browser itself.
const posted = new Map();
chrome.webRequest.onBeforeRequest.addListener(({ url, method }) => method !== "GET" && remember(posted, url, true), PAGES);
chrome.webRequest.onBeforeRedirect.addListener(({ url, redirectUrl }) => posted.has(url) && remember(posted, redirectUrl, true), PAGES);

// Firefox reports a download before it knows the size.
const sizes = new Map();
chrome.webRequest.onHeadersReceived.addListener(
  ({ url, responseHeaders = [] }) => {
    const length = responseHeaders.find((h) => h.name.toLowerCase() === "content-length")?.value;
    if (length) remember(sizes, url, Number(length));
  },
  PAGES,
  ["responseHeaders"],
);

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  // Private windows stay private; history entries are reported here as well.
  if (item.state !== "in_progress" || item.incognito || item.byExtensionId || !/^https?:/.test(url)) return;
  // The events above may arrive a moment later than this one.
  for (let i = 0; i < 15 && !sizes.has(url) && !posted.has(url); i++) await new Promise((r) => setTimeout(r, 20));
  if (posted.has(url) || posted.has(item.url)) return;

  const { intercept, minSize, skip, sites } = await settings();
  const size = Math.max(item.fileSize ?? -1, item.totalBytes ?? -1, sizes.get(url) ?? -1);
  if (!intercept || (size >= 0 && size < minSize * 1024)) return;
  const fileName = item.filename?.split(/[\\/]/).pop();
  const endings = [new URL(url).pathname, fileName ?? ""].map((n) => n.split(".").pop().toLowerCase());
  if (endings.some((e) => words(skip).includes(e))) return;
  const from = [item.referrer, url].filter((u) => URL.canParse(u ?? "")).map((u) => new URL(u).hostname);
  if (from.some((h) => sites.includes(h))) return;

  // The browser carries on until the app has confirmed. Pausing it would be
  // tidier, but Firefox loses downloads that are paused right at the start.
  if (!(await send([url], { referer: item.referrer, fileName, storeId: item.cookieStoreId }, true))) return;
  await chrome.downloads.cancel(item.id).catch(() => {});
  const [copy] = await chrome.downloads.search({ id: item.id }).catch(() => []);
  if (copy?.state === "complete") await chrome.downloads.removeFile(item.id).catch(() => {});
  await chrome.downloads.erase({ id: item.id }).catch(() => {});
});

// ---- context menu ----------------------------------------------------------

function createMenus() {
  chrome.contextMenus.removeAll(() => {
    const add = (id, contexts) => chrome.contextMenus.create({ id, contexts, title: chrome.i18n.getMessage(id) }, () => void chrome.runtime.lastError);
    add("menuLink", ["link", "image", "video", "audio"]);
    add("menuPage", ["page"]);
  });
}
// Both, because a browser may forget menus when it restarts.
chrome.runtime.onStartup.addListener(createMenus);
chrome.runtime.onInstalled.addListener(({ reason }) => {
  createMenus();
  if (reason === "install") chrome.runtime.openOptionsPage();
  // Pairing codes are a thing of the past.
  chrome.storage.local.remove(["port", "token"]);
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  let urls = [info.linkUrl || info.srcUrl];
  if (info.menuItemId === "menuPage") {
    const [{ result }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => [...document.links].map((a) => a.href),
    });
    urls = [...new Set(result)].filter((u) => URL.canParse(u) && FILES.test(new URL(u).pathname));
  }
  urls = urls.filter((u) => /^(https?|magnet):/.test(u ?? "")).slice(0, 1000);
  const ok = urls.length > 0 && (await send(urls, { referer: info.pageUrl, storeId: tab?.cookieStoreId }));
  flash(tab?.id, ok ? "✓" : "!");
});

function flash(tabId, text) {
  chrome.action.setBadgeText({ tabId, text });
  setTimeout(() => showCount(tabId), 2000);
}

// ---- media on the current page ---------------------------------------------

const key = (tabId) => `media${tabId}`;
const mediaOf = async (tabId) => (await chrome.storage.session.get(key(tabId)))[key(tabId)] ?? [];

async function showCount(tabId) {
  const n = (await mediaOf(tabId)).length;
  chrome.action.setBadgeText({ tabId, text: n ? String(n) : "" }).catch(() => {});
}

let queue = Promise.resolve();
chrome.webRequest.onHeadersReceived.addListener(
  ({ tabId, url, type, responseHeaders = [], statusCode }) => {
    if (tabId < 0) return;
    if (type === "main_frame") {
      queue = queue.then(() => chrome.storage.session.remove(key(tabId)));
      return;
    }
    if (statusCode >= 300) return;
    const header = (name) => responseHeaders.find((h) => h.name.toLowerCase() === name)?.value ?? "";
    const mime = header("content-type").split(";")[0].trim().toLowerCase();
    const path = new URL(url).pathname;
    const playlist = /mpegurl/.test(mime) || /\.m3u8$/i.test(path);
    const file = /^(video|audio)\//.test(mime) && !/mp2t|iso\.segment/.test(mime) && !/\.(ts|m4s)$/i.test(path);
    if (!playlist && !file) return;
    const size = Number(header("content-range").split("/")[1] || header("content-length")) || 0;
    // Tiny files are interface sounds or stream fragments.
    if (file && size && size < 200_000) return;
    // One after another, otherwise parallel responses overwrite each other.
    queue = queue.then(async () => {
      const list = await mediaOf(tabId);
      if (list.length >= MAX_MEDIA || list.some((m) => m.url === url)) return;
      const name = decodeURIComponent(path.split("/").pop() || "media").slice(0, 120);
      await chrome.storage.session.set({ [key(tabId)]: [...list, { url, name, size, playlist }] });
      await showCount(tabId);
    }).catch(() => {});
  },
  { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "media", "xmlhttprequest", "other"] },
  ["responseHeaders"],
);
chrome.tabs.onRemoved.addListener((tabId) => chrome.storage.session.remove(key(tabId)));
chrome.action.setBadgeBackgroundColor({ color: "#2f8f83" });

// ---- popup and options -----------------------------------------------------

chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  const actions = {
    status,
    media: () => mediaOf(message.tabId),
    send: () => send([message.url], { referer: message.referer }),
  };
  actions[message.type]?.().then(reply);
  return true;
});
