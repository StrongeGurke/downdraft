//! Simulated engine for working on the UI in a normal browser (`npm run dev`).

import type { Backend } from "./api";
import type { Component, Item, Loaded, NewDownload, Progress, Queue, Segment, Settings } from "./types";

const MB = 1024 * 1024;
const handlers = new Map<string, ((p: never) => void)[]>();
const emit = (event: string, payload: unknown) => handlers.get(event)?.forEach((h) => h(payload as never));
const engine = (type: string, data: unknown) => emit("engine", { type, data: structuredClone(data) });
const params = new URLSearchParams(location.search);

const types = {
  video: "mp4 mkv webm avi mov m4v ts", audio: "mp3 flac wav ogg m4a opus", image: "jpg png gif webp svg tiff avif", document: "pdf docx xlsx pptx odt txt md", ebook: "epub mobi azw3 cbz",
  archive: "zip rar 7z tar gz xz zst", disk: "iso img vhdx qcow2", program: "exe msi msix apk dmg", subtitle: "srt ass vtt", font: "ttf otf woff2", data: "json csv xml parquet sql", model: "stl obj step 3mf glb", torrent: "torrent nzb",
};
const settings: Settings = {
  version: 2, downloadDir: "D:\\Downloads", useCategoryDirs: false,
  categories: Object.entries(types).map(([id, ext]) => ({
    id, name: "", extensions: ext.split(" "), dir: id, ownDir: false, connections: null, speedLimit: 0, queue: null, route: null,
    scan: ["document", "archive", "disk", "program"].includes(id), after: "none", browser: "default", upload: null,
  })),
  maxActive: 4, connections: 8, retries: 6, limitEnabled: false, speedLimit: 5 * MB, userAgent: "Mozilla/5.0 Downdraft",
  route: "direct", p2pRoute: "vpn", useSystemProxy: true, proxyUrl: "", vpnInterface: "",
  torrent: { dht: true, upload: true, uploadLimit: 0, peers: 80, seed: { mode: "ratio", ratio: 1.5, hours: 24 }, seedSites: [{ host: "tracker.example.org", rule: { mode: "always", ratio: 1, hours: 24 } }], maxSeeding: 5 },
  usenet: { servers: [{ id: "n1", host: "news.example.org", port: 563, tls: true, username: "reader", connections: 20, backup: false, enabled: true }], repair: true, extract: true, cleanup: true },
  accounts: [{ id: "a1", provider: "torbox", name: "", links: false }, { id: "a2", provider: "realdebrid", name: "", links: true }],
  destinations: [{ id: "d1", name: "Proton Drive", kind: "proton", path: "Downdraft", deleteLocal: false }, { id: "d2", name: "Home server", kind: "webdav", path: "inbox", deleteLocal: false }],
  scan: "selected", reputation: "off", video: { quality: "best", container: "mp4", audio: "mp3", subtitles: false, languages: "en.*,de.*", metadata: true }, cloudFirst: "", cloudKeep: false, mascot: true,
  privacy: { httpsOnly: false, sendReferrer: true, stripTracking: true, historyDays: 0, clearOnExit: false, privateNotifications: false, warnRisky: true },
  consent: params.has("fresh") ? { version: 0, at: 0 } : { version: 1, at: 1 },
  watchClipboard: true, notifications: true, closeToTray: true, autostart: false, autoUpdate: true, effects: (params.get("effects") as Settings["effects"]) ?? "full", welcomed: !params.has("fresh"),
  theme: (params.get("theme") as Settings["theme"]) ?? "dark", accent: params.get("accent") ?? "leaf", language: (params.get("lang") as Settings["language"]) ?? "en",
  browserIntegration: true, confirmBrowser: true,
};
const queue = (id: string, name: string, over: Partial<Queue> = {}): Queue => ({
  id, name, running: true, maxActive: 3, onFinish: "none",
  schedule: { enabled: false, start: "01:00", stop: "07:00", days: Array(7).fill(true) }, ...over,
});
let queues = [queue("main", "Main"), queue("night", "Night shift", { running: false, onFinish: "shutdown", schedule: { enabled: true, start: "01:00", stop: "07:00", days: Array(7).fill(true) } })];

const files = (...names: string[]) => names.map((path, i) => ({ path, size: i ? 4096 : 37900 * MB, done: 0, selected: true }));
let nextId = 1;
function item(fileName: string, category: string, totalMb: number, over: Partial<Item> = {}): Item {
  const total = Math.round(totalMb * MB);
  const status = over.status ?? "completed";
  return {
    id: nextId++, url: `https://downloads.example.org/files/${encodeURIComponent(fileName)}`, referer: null, fileName, dir: "D:\\Downloads",
    category, queue: "main", kind: "http", status, total, downloaded: status === "completed" ? total : 0, resumable: true, segments: [],
    connections: null, speedLimit: 0, checksum: null, error: null, route: null, account: null, keep: false, upload: null, files: [], uploaded: 0, scan: null, report: null, seeding: false, video: null, moved: false, incognito: false, stage: "transfer", addedAt: Date.now() - nextId * 47 * 60_000,
    completedAt: status === "completed" ? Date.now() - nextId * 46 * 60_000 : null, ...over,
  };
}
function split(total: number, n: number, seed: number): Segment[] {
  const step = Math.floor(total / n);
  return Array.from({ length: n }, (_, i) => {
    const start = i * step;
    const end = i === n - 1 ? total : start + step;
    return { start, end, pos: Math.floor(start + (end - start) * (0.15 + 0.6 * Math.abs(Math.sin(seed + i * 1.7)))) };
  });
}

let items: Item[] = [
  item("debian-13.2.0-amd64-DVD-1.iso", "disk", 37900, { status: "active", kind: "torrent", route: "vpn", uploaded: 412 * MB, files: files("debian-13.2.0-amd64-DVD-1.iso", "SHA256SUMS", "README.txt") }),
  item("big-buck-bunny-2160p-60fps.mp4", "video", 6420, { status: "active" }),
  item("blender-5.0.1-windows-x64.zip", "archive", 4120, { status: "active" }),
  item("open-street-tiles-2025.nzb", "archive", 2210, { status: "active", kind: "usenet", stage: "repairing" }),
  item("field-recordings-vol-4.flac", "audio", 318, { status: "queued" }),
  item("openstreetmap-europe.pbf", "other", 31200, { status: "paused", queue: "night", downloaded: 9800 * MB }),
  item("annual-report-2025.pdf", "document", 14.2, { status: "failed", downloaded: 3 * MB, error: { code: "expired", message: "HTTP 403" } }),
  item("inkscape-1.4.2-x64.msi", "program", 118, { scan: "clean" }),
  item("conference-keynote.ts", "video", 890, { kind: "hls" }),
  item("satellite-composite.tiff", "image", 246, { upload: "d1", moved: true }),
  item("sensor-log-2025-11.csv", "data", 38.4),
  item("arch-linux-2025.12.01", "disk", 1210, { kind: "remote", keep: true, account: "a1" }),
  item("fedora-workstation-44.iso", "disk", 2300, { kind: "torrent", seeding: true, uploaded: 1700 * MB }),
  item("Big Buck Bunny.mp4", "video", 340, { kind: "video" }),
];
items.forEach((i, n) => {
  if (i.status === "active" && i.kind !== "usenet") i.segments = split(i.total!, n === 0 ? 14 : 8, n);
});
if (params.has("empty")) items = [];
if (params.has("many")) for (let i = 0; i < 5000; i++) items.push(item(`dataset-part-${String(i).padStart(4, "0")}.zip`, "archive", 5 + (i % 90)));

const speeds = new Map<number, number>();
setInterval(() => {
  const active = items.filter((i) => i.status === "active");
  if (!active.length) return;
  engine("seeds", items.filter((i) => i.seeding).map((i) => ({ id: i.id, speed: 0.4 * MB, uploaded: (i.uploaded += 0.1 * MB), peers: 7 })));
  const time = performance.now() / 1000;
  engine("progress", active.map((i): Progress => {
    const rest = { uploadSpeed: i.kind === "torrent" ? 1.3 * MB : 0, uploaded: i.uploaded, percent: null, files: i.files.map((f, n) => (n ? f.size : i.downloaded)), stage: i.stage };
    if (i.stage !== "transfer") return { id: i.id, downloaded: i.total!, total: i.total, speed: 0, connections: 0, segments: [], ...rest, percent: Math.floor(time * 4) % 100 };
    const target = (i.id === 1 ? 46 : 14 + i.id * 3) * MB * (1 + 0.25 * Math.sin(time / 3 + i.id) + 0.12 * Math.sin(time * 1.9 + i.id * 2));
    const speed = (speeds.get(i.id) ?? 0) + (target - (speeds.get(i.id) ?? 0)) * 0.2;
    speeds.set(i.id, speed);
    let budget = speed / 4;
    const open = i.segments.filter((s) => s.pos < s.end);
    for (const s of open) s.pos = Math.min(s.end, Math.floor(s.pos + budget / open.length));
    i.downloaded = i.segments.reduce((a, s) => a + s.pos - s.start, 0);
    if (!open.length) finish(i);
    return { id: i.id, downloaded: i.downloaded, total: i.total, speed, connections: open.length, segments: i.segments, ...rest };
  }));
}, 250);

function finish(i: Item) {
  Object.assign(i, { status: "completed", downloaded: i.total, segments: [], completedAt: Date.now() });
  engine("item", i);
  engine("finished", { id: i.id, ok: true });
}
function update(ids: number[], fn: (i: Item) => void) {
  for (const i of items.filter((x) => ids.includes(x.id))) {
    fn(i);
    engine("item", i);
  }
}

const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const components: Component[] = [
  { id: "tor", name: "Tor Expert Bundle", version: "15.0.4", publisher: "The Tor Project", license: "BSD-3-Clause", url: "", size: 22 * MB, installed: false, external: false },
  { id: "7zip", name: "7-Zip", version: "25.01", publisher: "Igor Pavlov", license: "LGPL-2.1", url: "", size: 1.6 * MB, installed: true, external: true },
  { id: "rclone", name: "rclone", version: "1.72.1", publisher: "rclone.org", license: "MIT", url: "", size: 27 * MB, installed: true, external: false },
  { id: "proton", name: "Proton Drive CLI", version: "1.0.0", publisher: "Proton AG", license: "GPL-3.0", url: "", size: 48 * MB, installed: false, external: false },
  { id: "yt-dlp", name: "yt-dlp", version: "2026.12.12", publisher: "yt-dlp", license: "Unlicense", url: "", size: 23 * MB, installed: params.has("video"), external: false },
  { id: "ffmpeg", name: "FFmpeg", version: "9.1", publisher: "Gyan Doshi, FFmpeg", license: "GPL-3.0", url: "", size: 114 * MB, installed: params.has("video"), external: false },
  { id: "deno", name: "Deno", version: "2.9.10", publisher: "Deno Land", license: "MIT", url: "", size: 42 * MB, installed: params.has("video"), external: false },
];

const commands: Record<string, (a: never) => unknown> = {
  load: (): Loaded => ({
    items, queues, settings, version: "0.2.0", secrets: ["account:a1", "news:n1"], consentVersion: 1, hasScanner: true,
    providers: ["TorBox", "Real-Debrid", "AllDebrid", "Premiumize.me", "Debrid-Link", "Offcloud", "Deepbrid", "put.io", "1fichier"].map((name) => ({
      id: name.toLowerCase().replace(/\W|me$/g, ""), name, keyUrl: "https://example.org", torrents: name !== "1fichier", usenet: name === "TorBox", links: name !== "TorBox", web: name === "TorBox", library: name !== "1fichier", airlock: name === "TorBox", signIn: name === "TorBox", manage: name === "TorBox",
    })),
    services: [
      { id: "proton", name: "Proton Drive", fields: [] },
      { id: "webdav", name: "WebDAV, Nextcloud", fields: [{ key: "url", secret: false, optional: false }, { key: "user", secret: false, optional: false }, { key: "pass", secret: true, optional: false }] },
      { id: "drive", name: "Google Drive", fields: [] },
    ],
    components,
    update: params.has("update") ? { version: "0.3.0", notes: "", ready: true, portable: false } : { version: null, notes: "", ready: false, portable: false },
  }),
  probe: async ({ download }: { download: NewDownload }) => {
    await new Promise((r) => setTimeout(r, 500));
    if (download.source || download.url.startsWith("magnet:")) {
      if (!settings.consent.version) throw { code: "consent", message: "" };
      const list = ["disc-1.iso", "disc-2.iso", "docs/README.txt", "docs/SHA256SUMS"].map((path, i) => ({ path, size: i < 2 ? 700 * MB : 4096, done: 0, selected: true }));
      return { fileName: "Example Linux 12", total: 1400 * MB, resumable: true, kind: "torrent", category: "torrent", dir: "D:\\Downloads", duplicate: null, files: list, source: null, page: false, video: null };
    }
    if (download.url.includes("404")) throw { code: "expired", message: "HTTP 404" };
    if (download.url.includes("watch"))
      return params.has("video")
        ? { fileName: "Big Buck Bunny", total: 340 * MB, resumable: true, kind: "video", category: "video", dir: "D:\\Downloads", duplicate: null, files: [], source: null, page: true, video: { title: "Big Buck Bunny", size: 340 * MB, heights: [2160, 1080, 720], entries: [] } }
        : { fileName: "watch", total: null, resumable: false, kind: "http", category: "other", dir: "D:\\Downloads", duplicate: null, files: [], source: null, page: true, video: null };
    const fileName = decodeURIComponent(new URL(download.url).pathname.split("/").pop() || "download");
    return { fileName, total: 734 * MB, resumable: true, kind: "http", category: "archive", dir: "D:\\Downloads", duplicate: null, files: [], source: null, page: false, video: null };
  },
  expand: ({ text }: { text: string }) => text.split(/\s+/).filter((u) => /^(https?:\/\/.|magnet:)/.test(u)),
  add: ({ downloads, start }: { downloads: NewDownload[]; start: boolean }) =>
    downloads.map((d) => {
      const total = 200 + Math.random() * 600;
      const i = item(d.fileName || new URL(d.url).pathname.split("/").pop() || "download", "archive", total, { status: start ? "active" : "paused", url: d.url, addedAt: Date.now() });
      i.segments = split(i.total!, 8, i.id).map((s) => ({ ...s, pos: s.start }));
      items.unshift(i);
      engine("item", i);
      return i.id;
    }),
  pause: ({ ids }: { ids: number[] }) => update(ids, (i) => i.status !== "completed" && (i.status = "paused")),
  resume: ({ ids }: { ids: number[] }) => update(ids, (i) => {
    if (i.status === "completed") return;
    i.status = "active";
    i.error = null;
    if (!i.segments.length) i.segments = split(i.total!, 8, i.id);
  }),
  restart: ({ ids }: { ids: number[] }) => update(ids, (i) => Object.assign(i, { status: "active", segments: split(i.total!, 8, i.id).map((s) => ({ ...s, pos: s.start })) })),
  remove: ({ ids }: { ids: number[] }) => {
    items = items.filter((i) => !ids.includes(i.id));
    ids.forEach((id) => engine("removed", id));
  },
  move_to_queue: ({ ids, queue }: { ids: number[]; queue: string }) => update(ids, (i) => (i.queue = queue)),
  configure: ({ id, speedLimit, connections }: { id: number; speedLimit: number; connections: number | null }) => update([id], (i) => Object.assign(i, { speedLimit, connections })),
  set_url: ({ id, url }: { id: number; url: string }) => update([id], (i) => (i.url = url)),
  save_queue: ({ queue }: { queue: Queue }) => {
    queues = queues.some((q) => q.id === queue.id) ? queues.map((q) => (q.id === queue.id ? queue : q)) : [...queues, queue];
    engine("queues", queues);
  },
  remove_queue: ({ id }: { id: string }) => {
    queues = queues.filter((q) => q.id !== id);
    engine("queues", queues);
  },
  set_queue_running: ({ id, running }: { id: string; running: boolean }) => {
    queues = queues.map((q) => (q.id === id ? { ...q, running } : q));
    engine("queues", queues);
  },
  set_settings: ({ settings: s }: { settings: Settings }) => {
    Object.assign(settings, s);
    engine("settings", settings);
  },
  accept_terms: () => {
    settings.consent = { version: 1, at: Date.now() };
    engine("settings", settings);
  },
  set_secret: ({ name }: { name: string }) => ["account:a1", "news:n1", name],
  interfaces: () => [{ name: "ProtonVPN", description: "WireGuard Tunnel", tunnel: true, up: true }, { name: "Ethernet", description: "", tunnel: false, up: true }],
  check_route: async ({ route }: { route: string }) => (await wait(900), { ip: route === "direct" ? "203.0.113.20" : "198.51.100.7", tor: route === "tor" }),
  check_news: () => wait(700),
  components: () => components,
  install_component: async ({ id }: { id: string }) => {
    const c = components.find((x) => x.id === id)!;
    for (let i = 1; i <= 20; i++) {
      await wait(90);
      engine("component", { id, received: (c.size * i) / 20, done: i === 20, error: null });
    }
    c.installed = true;
    return components;
  },
  remove_component: ({ id }: { id: string }) => components.map((c) => (c.id === id ? Object.assign(c, { installed: false }) : c)),
  account_info: async () => (await wait(600), { user: "", downloaded: 0, airlocked: 0, plan: "Pro", expires: "2026-08-01T00:00:00Z" }),
  library: async () => {
    await wait(400);
    return [
      { id: "torrents/1", queued: false, tags: ["linux"], state: "cached", name: "Example Linux 12 (all editions)", size: 9400 * MB, progress: 1, speed: 0, ready: true, failed: false, airlocked: true, files: [{ path: "Example/intro.mp4", size: 90 * MB, reference: "torrents/1/0" }, { path: "Example/disc.iso", size: 9310 * MB, reference: "torrents/1/1" }] },
      { id: "torrents/2", queued: false, tags: [], state: "downloading", name: "Public domain film collection", size: 21800 * MB, progress: 0.43, speed: 61 * MB, ready: false, failed: false, airlocked: false, files: [] },
      { id: "webdl/3", queued: false, tags: [], state: "completed", name: "open-data-climate-1950-2025", size: 3100 * MB, progress: 1, speed: 0, ready: true, failed: false, airlocked: false, files: [] },
    ];
  },
  fetch_from_library: () => 1,
  is_cached: () => true,
  feeds: () => [{ id: "1", name: "Linux releases", url: "https://example.org/rss", kind: "torrent", minutes: 60, paused: false }],
  stream: async () => { await wait(500); throw { code: "network", message: "" }; },
  start_sign_in: () => ({ code: "K7QF-29", url: "https://example.org", deviceCode: "x", interval: 5 }),
  finish_sign_in: () => false,
  open_file: ({ id, confirmed }: { id: number; confirmed: boolean }) => (items.find((i) => i.id === id)?.category === "program" && !confirmed ? "program" : null),
  check_storage: () => wait(700),
  check_update: async () => (await wait(600), { version: null, notes: "", ready: false, portable: false }),
};

export const backend: Backend = {
  invoke: async (command, args) => structuredClone(await commands[command]?.(args as never)) as never,
  listen: async (event, handler) => handlers.set(event, [...(handlers.get(event) ?? []), handler]),
  pickFolder: async () => "D:\\Downloads\\Picked",
  window: async () => {},
};
