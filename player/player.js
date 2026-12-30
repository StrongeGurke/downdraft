// Plays one file. The page only ever sees addresses on this computer.
const { invoke } = window.__TAURI__.core;
const $ = (s) => document.querySelector(s);
const video = $("video");
const note = $("#note");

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

video.onloadeddata = () => say("");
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
