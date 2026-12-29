//! Simulated engine for working on the UI in a normal browser (`npm run dev`).

import type { Backend } from "./api";
import type { Item, Loaded, NewDownload, Queue, Segment, Settings } from "./types";

const MB = 1024 * 1024;
const handlers = new Map<string, ((p: never) => void)[]>();
const emit = (event: string, payload: unknown) => handlers.get(event)?.forEach((h) => h(payload as never));
const engine = (type: string, data: unknown) => emit("engine", { type, data: structuredClone(data) });
const params = new URLSearchParams(location.search);

const settings: Settings = {
  downloadDir: "D:\\Downloads", useCategoryDirs: true,
  categories: ["video", "audio", "image", "document", "archive", "program"].map((id) => ({ id, extensions: [], dir: id })),
  maxActive: 4, connections: 8, retries: 6, limitEnabled: false, speedLimit: 5 * MB, userAgent: "Mozilla/5.0 Downdraft",
  proxyMode: "system", proxyUrl: "", watchClipboard: true, notifications: true, closeToTray: true, autostart: false,
  theme: (params.get("theme") as Settings["theme"]) ?? "dark", accent: params.get("accent") ?? "current", language: (params.get("lang") as Settings["language"]) ?? "en",
  browserIntegration: true, browserPort: 47615, browserToken: "0".repeat(48), confirmBrowser: true,
};
const queue = (id: string, name: string, over: Partial<Queue> = {}): Queue => ({
  id, name, running: true, maxActive: 3, onFinish: "none",
  schedule: { enabled: false, start: "01:00", stop: "07:00", days: Array(7).fill(true) }, ...over,
});
let queues = [queue("main", "Main"), queue("night", "Night shift", { running: false, onFinish: "shutdown", schedule: { enabled: true, start: "01:00", stop: "07:00", days: Array(7).fill(true) } })];

let nextId = 1;
function item(fileName: string, category: string, totalMb: number, over: Partial<Item> = {}): Item {
  const total = Math.round(totalMb * MB);
  const status = over.status ?? "completed";
  return {
    id: nextId++, url: `https://downloads.example.org/files/${encodeURIComponent(fileName)}`, referer: null, fileName, dir: `D:\\Downloads\\${category}`,
    category, queue: "main", kind: "http", status, total, downloaded: status === "completed" ? total : 0, resumable: true, segments: [],
    connections: null, speedLimit: 0, checksum: null, error: null, addedAt: Date.now() - nextId * 47 * 60_000,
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
  item("debian-13.2.0-amd64-DVD-1.iso", "archive", 37900, { status: "active" }),
  item("big-buck-bunny-2160p-60fps.mp4", "video", 6420, { status: "active" }),
  item("blender-5.0.1-windows-x64.zip", "archive", 4120, { status: "active" }),
  item("field-recordings-vol-4.flac", "audio", 318, { status: "queued" }),
  item("openstreetmap-europe.pbf", "other", 31200, { status: "paused", queue: "night", downloaded: 9800 * MB }),
  item("annual-report-2025.pdf", "document", 14.2, { status: "failed", downloaded: 3 * MB, error: { code: "expired", message: "HTTP 403" } }),
  item("inkscape-1.4.2-x64.msi", "program", 118),
  item("conference-keynote.ts", "video", 890, { kind: "hls" }),
  item("satellite-composite.tiff", "image", 246),
  item("sensor-log-2025-11.csv", "document", 38.4),
];
items.forEach((i, n) => {
  if (i.status === "active") i.segments = split(i.total!, n === 0 ? 14 : 8, n);
});
if (params.has("empty")) items = [];
if (params.has("many")) for (let i = 0; i < 5000; i++) items.push(item(`dataset-part-${String(i).padStart(4, "0")}.zip`, "archive", 5 + (i % 90)));

const speeds = new Map<number, number>();
setInterval(() => {
  const active = items.filter((i) => i.status === "active");
  if (!active.length) return;
  const time = performance.now() / 1000;
  engine("progress", active.map((i) => {
    const target = (i.id === 1 ? 46 : 14 + i.id * 3) * MB * (1 + 0.25 * Math.sin(time / 3 + i.id) + 0.12 * Math.sin(time * 1.9 + i.id * 2));
    const speed = (speeds.get(i.id) ?? 0) + (target - (speeds.get(i.id) ?? 0)) * 0.2;
    speeds.set(i.id, speed);
    let budget = speed / 4;
    const open = i.segments.filter((s) => s.pos < s.end);
    for (const s of open) s.pos = Math.min(s.end, Math.floor(s.pos + budget / open.length));
    i.downloaded = i.segments.reduce((a, s) => a + s.pos - s.start, 0);
    if (!open.length) finish(i);
    return { id: i.id, downloaded: i.downloaded, total: i.total, speed, connections: open.length, segments: i.segments };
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

const commands: Record<string, (a: never) => unknown> = {
  load: (): Loaded => ({ items, queues, settings, version: "0.1.0", systemGerman: navigator.language.startsWith("de") }),
  probe: async ({ download }: { download: NewDownload }) => {
    await new Promise((r) => setTimeout(r, 500));
    if (download.url.includes("404")) throw { code: "expired", message: "HTTP 404" };
    const fileName = decodeURIComponent(new URL(download.url).pathname.split("/").pop() || "download");
    return { fileName, total: 734 * MB, resumable: true, kind: "http", category: "archive", dir: "D:\\Downloads\\Archives", duplicate: null };
  },
  expand: ({ text }: { text: string }) => text.split(/\s+/).filter((u) => /^https?:\/\/./.test(u)),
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
  new_token: () => "1".repeat(48),
};

export const backend: Backend = {
  invoke: async (command, args) => structuredClone(await commands[command]?.(args as never)) as never,
  listen: async (event, handler) => handlers.set(event, [...(handlers.get(event) ?? []), handler]),
  pickFolder: async () => "D:\\Downloads\\Picked",
  window: async () => {},
};
