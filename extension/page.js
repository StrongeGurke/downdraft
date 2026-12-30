// Shared by the popup and the options page.
const $ = (id) => document.getElementById(id);
const text = (id, ...values) => chrome.i18n.getMessage(id, values);
const ask = (message) => chrome.runtime.sendMessage(message);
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

async function showSite(saved) {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!/^https?:/.test(tab?.url ?? "")) return;
  const host = Rules.hostOf(tab.url);
  $("siteRow").hidden = false;
  $("siteName").textContent = text("siteRule", host);
  const lists = { sites: saved.sites, always: saved.always, noMedia: saved.noMedia };
  /** Puts the host on a list or takes it off, and saves. */
  const set = (name, on) => {
    lists[name] = lists[name].filter((s) => s !== host);
    if (on) lists[name] = [...lists[name], host];
    chrome.storage.local.set({ [name]: lists[name] });
  };
  $("rule").value = Rules.listed(lists.sites, host) ? "never" : Rules.listed(lists.always, host) ? "always" : "default";
  $("rule").onchange = (e) => {
    set("sites", e.target.value === "never");
    set("always", e.target.value === "always");
  };
  $("siteMedia").checked = !Rules.listed(lists.noMedia, host);
  $("siteMedia").onchange = (e) => set("noMedia", !e.target.checked);
}

async function showMedia() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const list = await ask({ type: "media", tabId: tab.id });
  if (!list.length) {
    const p = document.createElement("p");
    p.textContent = text("noMedia");
    $("media").append(p);
    return;
  }
  const boxes = list.map((m) => {
    const [label, box, name, info] = ["label", "input", "span", "span"].map((t) => document.createElement(t));
    box.type = "checkbox";
    name.textContent = name.title = m.name;
    name.title = `${m.name}\n${Rules.hostOf(m.url)}`;
    info.textContent = [text(m.kind), m.size && m.kind !== "stream" ? `${(m.size / 1048576).toFixed(1)} MB` : ""].filter(Boolean).join(", ");
    label.append(box, name, info);
    $("media").append(label);
    return box;
  });
  const chosen = () => list.filter((_, i) => boxes[i].checked);
  const update = () => ($("send").disabled = !chosen().length);
  boxes.forEach((b) => (b.onchange = update));
  $("all").onchange = (e) => {
    boxes.forEach((b) => (b.checked = e.target.checked));
    update();
  };
  $("pick").hidden = false;
  $("send").onclick = async () => {
    $("send").disabled = true;
    // The app names a stream after its playlist, so pass the shown name on.
    const media = chosen().map((m) => ({ url: m.url, fileName: m.kind === "stream" ? m.name.replace(/\.m3u8$/i, ".ts") : m.name }));
    const ok = await ask({ type: "send", media, referer: tab.url, storeId: tab.cookieStoreId });
    $("result").textContent = text(ok ? "sent" : "notSent");
    update();
  };
}

async function start() {
  const saved = await chrome.storage.local.get(Rules.DEFAULTS);
  const save = (values) => chrome.storage.local.set(values);
  $("intercept").checked = saved.intercept;
  $("intercept").onchange = (e) => save({ intercept: e.target.checked });
  showStatus();
  showAccess();
  if ($("media")) {
    $("options").onclick = () => chrome.runtime.openOptionsPage();
    showSite(saved);
    showMedia();
    return;
  }
  $("minSize").value = saved.minSize;
  $("skip").value = saved.skip;
  for (const name of ["sites", "always", "noMedia"]) {
    $(name).value = saved[name].join(" ");
    $(name).onchange = (e) => save({ [name]: e.target.value.toLowerCase().split(/[\s,]+/).filter(Boolean) });
  }
  $("minSize").onchange = (e) => save({ minSize: Math.max(0, Number(e.target.value) || 0) });
  $("skip").onchange = (e) => save({ skip: e.target.value });
  // The app may be installed while this page is open.
  addEventListener("focus", showStatus);
}
start();
