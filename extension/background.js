// Works as a Chrome service worker and as a Firefox event page. Data only ever
// goes to the Downdraft app on 127.0.0.1.

const DEFAULTS = { port: 47615, token: "", intercept: true, minSize: 512, skip: "" };
const FILES =
  /\.(mp4|mkv|webm|avi|mov|wmv|m4v|mp3|flac|wav|aac|ogg|m4a|opus|pdf|docx?|xlsx?|pptx?|epub|zip|rar|7z|tar|gz|bz2|xz|zst|tgz|iso|img|exe|msi|msix|apk|dmg|deb|rpm|appimage|m3u8)$/i;
const MAX_MEDIA = 30;

const settings = () => chrome.storage.local.get(DEFAULTS);

async function request(path, body) {
  const { port, token } = await settings();
  const response = await fetch(`http://127.0.0.1:${port}/v1/${path}`, {
    method: body ? "POST" : "GET",
    headers: { Authorization: `Bearer ${token}` },
    body: body && JSON.stringify(body),
    signal: AbortSignal.timeout(4000),
  });
  return response.status;
}

async function status() {
  try {
    return (await request("ping")) === 200 ? "connected" : "unpaired";
  } catch {
    return "offline";
  }
}

/** Adds what the server needs to accept the request a second time. */
async function describe(url, { referer, fileName, storeId } = {}) {
  const cookies = await chrome.cookies.getAll({ url, ...(storeId && { storeId }) }).catch(() => []);
  return {
    url,
    referer: /^https?:/.test(referer ?? "") ? referer : null,
    userAgent: navigator.userAgent,
    fileName: fileName || null,
    cookie: cookies.map((c) => `${c.name}=${c.value}`).join("; "),
  };
}

async function send(urls, context) {
  const downloads = await Promise.all(urls.map((url) => describe(url, context)));
  try {
    return (await request("add", { downloads })) === 200;
  } catch {
    return false;
  }
}

// ---- catching browser downloads --------------------------------------------

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  // Private windows stay private; history entries are reported here as well.
  if (item.state !== "in_progress" || item.incognito || item.byExtensionId || !/^https?:/.test(url)) return;
  const { intercept, token, minSize, skip } = await settings();
  if (!intercept || !token) return;
  const size = Math.max(item.fileSize ?? -1, item.totalBytes ?? -1);
  if (size >= 0 && size < minSize * 1024) return;
  const extension = new URL(url).pathname.split(".").pop().toLowerCase();
  if (skip.toLowerCase().split(/[\s,.]+/).filter(Boolean).includes(extension)) return;

  // Hold the browser's copy until the app has confirmed.
  await chrome.downloads.pause(item.id).catch(() => {});
  const fileName = item.filename?.split(/[\\/]/).pop();
  if (await send([url], { referer: item.referrer, fileName })) {
    await chrome.downloads.cancel(item.id).catch(() => {});
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
  } else {
    await chrome.downloads.resume(item.id).catch(() => {});
  }
});

// ---- context menu ----------------------------------------------------------

chrome.runtime.onInstalled.addListener(({ reason }) => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "link", title: chrome.i18n.getMessage("menuLink"), contexts: ["link", "image", "video", "audio"] });
    chrome.contextMenus.create({ id: "page", title: chrome.i18n.getMessage("menuPage"), contexts: ["page"] });
  });
  if (reason === "install") chrome.runtime.openOptionsPage();
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  let urls = [info.linkUrl || info.srcUrl];
  if (info.menuItemId === "page") {
    const [{ result }] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => [...document.links].map((a) => a.href),
    });
    urls = [...new Set(result)].filter((u) => URL.canParse(u) && FILES.test(new URL(u).pathname));
  }
  urls = urls.filter((u) => /^https?:/.test(u ?? "")).slice(0, 1000);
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
