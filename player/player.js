// Plays one file. The page only ever sees addresses on this computer.
const { invoke } = window.__TAURI__.core;
const $ = (s) => document.querySelector(s);
const video = $("video");
const note = $("#note");
const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];

const now = await invoke("playing");
const t = Object.fromEntries(now.texts);
document.documentElement.lang = now.language;
document.documentElement.classList.toggle("light", now.light);
$("#other").textContent = t.otherPlayer;

const wish = { audio: null, subtitle: null, quality: null, original: false };
let hls = null;
let info = null;
let turn = 0;

const say = (text, bad = false) => {
  note.textContent = text;
  note.classList.toggle("bad", bad);
};
const failed = () => say(t.cannotPlay, true);

const get = (w) => (now.url ? { url: now.url, playlist: false, audios: [], subtitles: [] } : invoke("stream", { wish: w }));

function choices(id, label, key, list) {
  const box = $(id);
  box.hidden = list.length < 2;
  box.querySelector("span").textContent = label;
  const select = box.querySelector("select");
  select.replaceChildren(...list.map(([value, name]) => new Option(name, value ?? "", false, value === wish[key])));
  select.onchange = () => {
    wish[key] = select.value === "" ? null : Number(select.value);
    play();
  };
}

async function play() {
  const mine = ++turn;
  const at = video.currentTime || 0;
  hls?.destroy();
  hls = null;
  info = null;
  say(t.loading);
  try {
    const got = await get(wish);
    if (mine !== turn) return;
    info = got;
  } catch (e) {
    if (mine === turn) say(e.message || t.cannotPlay, true);
    return;
  }
  if (now.converts) {
    const heights = [[7, 2160], [6, 1440], [5, 1080], [4, 720], [3, 480]].map(([id, h]) => [id, `${h}p`]);
    choices("#quality", t.quality, "quality", [[null, t.original], ...heights]);
    choices("#audio", t.audioTrack, "audio", info.audios.map((a, i) => [i, a]));
    choices("#subtitle", t.subtitles, "subtitle", [[null, t.no], ...info.subtitles.map((s, i) => [i, s])]);
  }
  if (info.playlist) {
    hls = new Hls({ startPosition: at || -1 });
    hls.on(Hls.Events.ERROR, (_, e) => e.fatal && failed());
    hls.loadSource(info.url);
    hls.attachMedia(video);
  } else {
    video.src = info.url;
    video.currentTime = at;
  }
  video.play().catch(() => {});
}

// ---- speed, volume and where one was -----------------------------------------

// Stays in the profile of this window on this computer.
const load = (key) => {
  try {
    return JSON.parse(localStorage.getItem(key));
  } catch {
    return null;
  }
};
const store = (key, value) => {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Remembering is a convenience, nothing depends on it.
  }
};

const speed = $("#speed select");
$("#speed span").textContent = t.speed;
speed.replaceChildren(...SPEEDS.map((v) => new Option(`${v.toLocaleString(now.language)}×`, v)));
const setSpeed = (v) => {
  video.defaultPlaybackRate = video.playbackRate = v;
  speed.value = v;
  store("speed", v);
};
speed.onchange = () => setSpeed(Number(speed.value));
setSpeed(SPEEDS.includes(load("speed")) ? load("speed") : 1);

const volume = load("volume");
if (volume) Object.assign(video, { volume: volume.level, muted: volume.muted });
video.onvolumechange = () => store("volume", { level: video.volume, muted: video.muted });

/** Positions of the last 200 files, newest last. */
const positions = () => load("positions") ?? [];
function remember(at) {
  if (!now.memory) return;
  const others = positions().filter(([k]) => k !== now.memory);
  // The start and the credits are not worth returning to.
  const worth = at > 30 && (!Number.isFinite(video.duration) || at < video.duration - 60);
  store("positions", worth ? [...others, [now.memory, at]].slice(-200) : others);
}
let saved = 0;
video.ontimeupdate = () => {
  if (Math.abs(video.currentTime - saved) < 5) return;
  saved = video.currentTime;
  remember(saved);
};
video.onpause = () => remember(video.currentTime);
addEventListener("pagehide", () => remember(video.currentTime));
video.onloadedmetadata = () => {
  soundTracks();
  const before = positions().find(([k]) => k === now.memory)?.[1];
  if (before && video.currentTime < 1 && before < video.duration) video.currentTime = before;
  video.playbackRate = video.defaultPlaybackRate;
};

// ---- picture in picture and keys ---------------------------------------------

// ---- subtitles and sound tracks of files on this computer ---------------------

const look = load("subtitles") ?? { size: "medium", back: true };
function dress() {
  video.dataset.size = look.size;
  video.classList.toggle("clear", !look.back);
  store("subtitles", look);
}
$("#subsize span").textContent = t.subSize;
const size = $("#subsize select");
size.replaceChildren(...["small", "medium", "large"].map((v) => new Option(t[`sub${v[0].toUpperCase()}${v.slice(1)}`], v)));
size.value = look.size;
size.onchange = () => ((look.size = size.value), dress());
$("#subback span").textContent = t.subBack;
$("#subback input").checked = look.back;
$("#subback input").onchange = (e) => ((look.back = e.target.checked), dress());
dress();

function addTrack(language, text, shown) {
  const track = document.createElement("track");
  track.kind = "subtitles";
  track.label = language || t.subtitles;
  if (language) track.srclang = language;
  track.src = URL.createObjectURL(new Blob([text], { type: "text/vtt" }));
  video.append(track);
  if (shown) track.track.mode = "showing";
  $("#subsize").hidden = $("#subback").hidden = false;
}

if (now.url) {
  now.tracks.forEach(([language, text], i) => addTrack(language, text, i === 0));
  $("#subload").hidden = false;
  $("#subload").textContent = t.subLoad;
  $("#subload").onclick = () => $("#subfile").click();
  $("#subfile").onchange = async () => {
    const file = $("#subfile").files[0];
    if (!file || file.size > 2 << 20) return;
    let text = await file.text();
    if (/\.srt$/i.test(file.name)) text = `WEBVTT\n\n${text.replace(/\r/g, "").replace(/(\d\d:\d\d:\d\d),(\d{3})/g, "$1.$2")}`;
    [...video.textTracks].forEach((x) => (x.mode = "disabled"));
    addTrack("", text, true);
  };
}

/** Offers the sound tracks if the file has several and the web view tells. */
function soundTracks() {
  const list = [...(video.audioTracks ?? [])];
  if (now.converts || list.length < 2) return;
  const box = $("#audio");
  box.hidden = false;
  box.querySelector("span").textContent = t.audioTrack;
  const select = box.querySelector("select");
  select.replaceChildren(...list.map((a, i) => new Option(a.label || a.language || `${i + 1}`, i, false, a.enabled)));
  select.onchange = () => list.forEach((a, i) => (a.enabled = i === Number(select.value)));
}

const pip = async () => {
  try {
    await (document.pictureInPictureElement ? document.exitPictureInPicture() : video.requestPictureInPicture());
  } catch {
    // Not every file has a picture.
  }
};
$("#pip").hidden = !document.pictureInPictureEnabled;
$("#pip").textContent = t.pip;
$("#pip").onclick = pip;

const seek = (by) => (video.currentTime = Math.max(0, Math.min(video.currentTime + by, video.duration || Infinity)));
const step = (by) => setSpeed(SPEEDS[Math.max(0, Math.min(SPEEDS.indexOf(Number(speed.value)) + by, SPEEDS.length - 1))]);
const keys = {
  " ": () => (video.paused ? video.play().catch(() => {}) : video.pause()),
  ArrowLeft: () => seek(-5),
  ArrowRight: () => seek(5),
  j: () => seek(-10),
  l: () => seek(10),
  ArrowUp: () => (video.volume = Math.min(1, video.volume + 0.05)),
  ArrowDown: () => (video.volume = Math.max(0, video.volume - 0.05)),
  m: () => (video.muted = !video.muted),
  f: () => (document.fullscreenElement ? document.exitFullscreen() : video.requestFullscreen()),
  p: pip,
  "<": () => step(-1),
  ">": () => step(1),
};
keys.k = keys[" "];
addEventListener(
  "keydown",
  (e) => {
    // Lists and buttons keep their own keys.
    if (e.ctrlKey || e.altKey || e.metaKey || e.target.closest?.("select, button")) return;
    const action = keys[e.key];
    if (!action) return;
    e.preventDefault();
    e.stopPropagation();
    action();
  },
  true,
);

video.onloadeddata = () => say("");
video.onwaiting = () => info && say(t.buffering);
video.onplaying = video.oncanplay = () => say("");
video.onerror = () => info && failed();
$("#other").onclick = async () => {
  // Other players know every format, so they get the file as it is.
  try {
    const s = info && (info.original || now.url) ? info : await get({ ...wish, original: true });
    video.pause();
    await invoke("play_external", { url: s.url });
  } catch (e) {
    say(e.message || t.cannotPlay, true);
  }
};
play();
