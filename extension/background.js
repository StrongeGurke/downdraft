// Works as a Chrome service worker and as a Firefox event page. Data only ever
// goes to the Downdraft app on this computer, which the browser itself starts
// as a helper program ("native messaging").

// Chrome loads one file for a service worker, Firefox takes the list from the
// manifest.
if (typeof importScripts === "function") importScripts("rules.js");

const HOST = "io.github.strongegurke.downdraft";
const FILES =
  /\.(mp4|mkv|webm|avi|mov|wmv|m4v|mp3|flac|wav|aac|ogg|m4a|opus|pdf|docx?|xlsx?|pptx?|epub|zip|rar|7z|tar|gz|bz2|xz|zst|tgz|iso|img|exe|msi|msix|apk|dmg|deb|rpm|appimage|m3u8|torrent|nzb)$/i;
const MAX_MEDIA = 50;

const settings = () => chrome.storage.local.get(Rules.DEFAULTS);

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
async function describe(url, { referer, fileName, storeId, incognito } = {}) {
  const cookies = !/^https?:/.test(url) ? [] : await chrome.cookies.getAll({ url, ...(storeId && { storeId }) }).catch(() => []);
  return {
    url,
    referer: /^https?:/.test(referer ?? "") ? referer : null,
    userAgent: navigator.userAgent,
    fileName: fileName || null,
    // Nothing from a private window stays in the list or the history.
    incognito: !!incognito,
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

  const size = Math.max(item.fileSize ?? -1, item.totalBytes ?? -1, sizes.get(url) ?? -1);
  const fileName = item.filename?.split(/[\\/]/).pop();
  if (!Rules.catches({ url, referrer: item.referrer, fileName, size }, await settings())) return;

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
    add("menuLink", ["link"]);
    add("menuMedia", ["image", "video", "audio"]);
    add("menuSelection", ["selection"]);
    add("menuPage", ["page"]);
    add("menuOpen", ["action"]);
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

/** Links in the page, or only those in what is selected. Runs in the page. */
function collectLinks(selectedOnly) {
  if (!selectedOnly) return [...document.links].map((a) => a.href);
  const selection = getSelection();
  const marked = [...document.links].filter((a) => selection.containsNode(a, true)).map((a) => a.href);
  return marked.concat(selection.toString().match(/(https?:\/\/|magnet:\?)[^\s"'<>]+/g) ?? []);
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === "menuOpen") return void (await tell({ type: "show" }));
  let urls = [info.menuItemId === "menuMedia" ? info.srcUrl : info.linkUrl];
  if (info.menuItemId === "menuPage" || info.menuItemId === "menuSelection") {
    const selected = info.menuItemId === "menuSelection";
    const [{ result }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: collectLinks,
      args: [selected],
    });
    // What was marked is taken as it is, a whole page only for its files.
    urls = [...new Set(result)].filter((u) => selected || (URL.canParse(u) && FILES.test(new URL(u).pathname)));
  }
  urls = urls.filter((u) => /^(https?|magnet):/.test(u ?? "")).slice(0, 1000);
  const context = { referer: info.pageUrl, storeId: tab?.cookieStoreId, incognito: tab?.incognito };
  const ok = urls.length > 0 && (await send(urls, context));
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
    const kind = Rules.kind(url, mime);
    if (!kind) return;
    const size = Number(header("content-range").split("/")[1] || header("content-length")) || 0;
    // Tiny files are interface sounds or stream fragments.
    if (kind !== "stream" && size && size < 200_000) return;
    // One after another, otherwise parallel responses overwrite each other.
    queue = queue.then(async () => {
      const tab = await chrome.tabs.get(tabId).catch(() => null);
      // Private tabs are not looked at, and some sites are turned off.
      if (!tab || tab.incognito || !Rules.looksForMedia(tab.url, await settings())) return;
      const list = await mediaOf(tabId);
      const same = Rules.mediaKey(url);
      if (list.length >= MAX_MEDIA || list.some((m) => Rules.mediaKey(m.url) === same)) return;
      const name = Rules.mediaName(url, tab.title, kind);
      await chrome.storage.session.set({ [key(tabId)]: [...list, { url, name, size, kind }] });
      await showCount(tabId);
    }).catch(() => {});
  },
  { urls: ["http://*/*", "https://*/*"], types: ["main_frame", "media", "xmlhttprequest", "other"] },
  ["responseHeaders"],
);
chrome.tabs.onRemoved.addListener((tabId) => chrome.storage.session.remove(key(tabId)));
chrome.action.setBadgeBackgroundColor({ color: "#2f8f83" });

// ---- popup and options -----------------------------------------------------

/** Sends the chosen media of a page, each under its shown name. */
async function sendMedia({ media, referer, storeId }) {
  const downloads = await Promise.all(media.map((m) => describe(m.url, { referer, storeId, fileName: m.fileName })));
  const answer = await tell({ type: "add", downloads });
  return !!answer?.ok && answer.taken !== false;
}

chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  const actions = {
    status,
    media: () => mediaOf(message.tabId),
    send: () => sendMedia(message),
  };
  actions[message.type]?.().then(reply);
  return true;
});
