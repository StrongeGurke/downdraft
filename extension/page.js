// Shared by the popup and the options page.
const $ = (id) => document.getElementById(id);
const text = (id) => chrome.i18n.getMessage(id);
const ask = (message) => chrome.runtime.sendMessage(message);
const DEFAULTS = { port: 47615, token: "", intercept: true, minSize: 512, skip: "" };

for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = text(el.dataset.i18n);

async function showStatus() {
  const status = await ask({ type: "status" });
  $("status").textContent = text(status);
  $("status").className = status;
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
  $("intercept").checked = saved.intercept;
  showStatus();
  if ($("media")) {
    $("intercept").onchange = (e) => chrome.storage.local.set({ intercept: e.target.checked });
    $("options").onclick = () => chrome.runtime.openOptionsPage();
    showMedia();
    return;
  }
  for (const id of ["port", "token", "minSize", "skip"]) $(id).value = saved[id];
  $("save").onclick = async () => {
    await chrome.storage.local.set({
      port: Number($("port").value) || DEFAULTS.port,
      token: $("token").value.trim(),
      intercept: $("intercept").checked,
      minSize: Math.max(0, Number($("minSize").value) || 0),
      skip: $("skip").value,
    });
    showStatus();
  };
}
start();
