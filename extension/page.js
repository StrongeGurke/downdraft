// Shared by the popup and the options page.
const $ = (id) => document.getElementById(id);
const text = (id, ...values) => chrome.i18n.getMessage(id, values);
const ask = (message) => chrome.runtime.sendMessage(message);
const DEFAULTS = { intercept: true, minSize: 512, skip: "", sites: [] };
const EVERYWHERE = { origins: ["<all_urls>"] };

for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = text(el.dataset.i18n);

async function showStatus() {
  const status = await ask({ type: "status" });
  $("status").textContent = text(status);
  $("status").className = status;
  if ($("help")) $("help").textContent = text(`${status}Help`);
}

/** The browser lets people withdraw access to pages, which stops everything. */
async function showAccess() {
  $("allow").hidden = await chrome.permissions.contains(EVERYWHERE);
  $("allow").onclick = async () => ($("allow").hidden = await chrome.permissions.request(EVERYWHERE));
}

async function showSite(sites) {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!/^https?:/.test(tab?.url ?? "")) return;
  const { hostname } = new URL(tab.url);
  $("siteRow").hidden = false;
  $("siteName").textContent = text("site", hostname);
  $("site").checked = !sites.includes(hostname);
  $("site").onchange = (e) => {
    sites = e.target.checked ? sites.filter((s) => s !== hostname) : [...sites, hostname];
    chrome.storage.local.set({ sites });
  };
}

async function showMedia() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const list = await ask({ type: "media", tabId: tab.id });
  if (!list.length) {
    const p = document.createElement("p");
    p.textContent = text("noMedia");
    $("media").append(p);
  }
  for (const m of list) {
    const [button, name, info] = ["button", "span", "span"].map((t) => document.createElement(t));
    name.textContent = name.title = m.name;
    info.textContent = m.playlist ? "HLS" : m.size ? `${(m.size / 1048576).toFixed(1)} MB` : "";
    button.append(name, info);
    button.onclick = async () => {
      info.textContent = (await ask({ type: "send", url: m.url, referer: tab.url })) ? "✓" : "!";
    };
    $("media").append(button);
  }
}

async function start() {
  const saved = await chrome.storage.local.get(DEFAULTS);
  const save = (values) => chrome.storage.local.set(values);
  $("intercept").checked = saved.intercept;
  $("intercept").onchange = (e) => save({ intercept: e.target.checked });
  showStatus();
  showAccess();
  if ($("media")) {
    $("options").onclick = () => chrome.runtime.openOptionsPage();
    showSite(saved.sites);
    showMedia();
    return;
  }
  $("minSize").value = saved.minSize;
  $("skip").value = saved.skip;
  $("sites").value = saved.sites.join(" ");
  $("minSize").onchange = (e) => save({ minSize: Math.max(0, Number(e.target.value) || 0) });
  $("skip").onchange = (e) => save({ skip: e.target.value });
  $("sites").onchange = (e) => save({ sites: e.target.value.toLowerCase().split(/[\s,]+/).filter(Boolean) });
  // The app may be installed while this page is open.
  addEventListener("focus", showStatus);
}
start();
