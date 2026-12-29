import { api } from "./api";
import { errorText, locale, t } from "./i18n.svelte";
import type { EngineEvent, FinishAction, Item, NewDownload, Queue, Row, Settings } from "./types";

export const HISTORY = 160;

export type View = { kind: "status"; id: "all" | "active" | "unfinished" | "completed" | "failed" } | { kind: "category" | "queue"; id: string };
export type Dialog =
  | { kind: "add"; downloads: NewDownload[] }
  | { kind: "settings" }
  | { kind: "queue"; queue: Queue | null }
  | { kind: "remove"; ids: number[] }
  | { kind: "url"; id: number }
  | { kind: "countdown"; queue: string; action: FinishAction };

export interface Toast {
  id: number;
  text: string;
  tone: "info" | "good" | "bad";
  action?: { label: string; run: () => void };
}

class Store {
  ready = $state(false);
  rows = $state<Record<number, Row>>({});
  queues = $state<Queue[]>([]);
  settings = $state<Settings>(null!);
  version = $state("");
  view = $state<View>({ kind: "status", id: "all" });
  query = $state("");
  selection = $state<number[]>([]);
  details = $state(false);
  dialog = $state<Dialog | null>(null);
  toasts = $state<Toast[]>([]);
  /** Total speed samples, newest last. Replaced as a whole on every tick. */
  history = $state.raw<number[]>(Array(HISTORY).fill(0));
  histories = $state.raw<Record<number, number[]>>({});

  #german = false;
  #lastTick = 0;
  #toast = 0;

  all = $derived(Object.values(this.rows));
  active = $derived(this.all.filter((r) => r.status === "active"));
  speed = $derived(this.active.reduce((sum, r) => sum + r.speed, 0));
  remaining = $derived.by(() => {
    if (!this.active.length || !this.speed || this.active.some((r) => !r.total)) return null;
    return this.active.reduce((sum, r) => sum + r.total! - r.downloaded, 0) / this.speed;
  });
  visible = $derived.by(() => {
    const words = this.query.toLowerCase().split(/\s+/).filter(Boolean);
    return this.all
      .filter((r) => this.matches(r, this.view) && words.every((w) => r.fileName.toLowerCase().includes(w) || r.url.toLowerCase().includes(w)))
      .sort((a, b) => Number(b.status === "active") - Number(a.status === "active") || b.addedAt - a.addedAt || b.id - a.id);
  });
  selected = $derived(this.selection.map((id) => this.rows[id]).filter(Boolean));

  matches(r: Row, v: View): boolean {
    if (v.kind === "category") return r.category === v.id;
    if (v.kind === "queue") return r.queue === v.id && r.status !== "completed";
    if (v.id === "all") return true;
    return v.id === "unfinished" ? r.status !== "completed" : r.status === v.id;
  }

  async start() {
    await this.#load();
    await Promise.all([
      api.listen<EngineEvent>("engine", (e) => this.#apply(e)),
      api.listen("resync", () => this.#load()),
      api.listen<NewDownload[]>("offer", (downloads) => (this.dialog = { kind: "add", downloads })),
      api.listen<string[]>("clipboard", (urls) => this.#offerClipboard(urls)),
      api.listen("bridge-error", () => this.toast(t("tBridge"), "bad")),
    ]);
    setInterval(() => this.#idleTick(), 250);
    this.ready = true;
  }

  async #load() {
    const d = await api.load();
    this.rows = Object.fromEntries(d.items.map((i) => [i.id, toRow(i, this.rows[i.id])]));
    this.queues = d.queues;
    this.version = d.version;
    this.#german = d.systemGerman;
    this.#useSettings(d.settings);
  }

  #useSettings(s: Settings) {
    this.settings = s;
    locale.lang = s.language === "system" ? (this.#german ? "de" : "en") : s.language;
    document.documentElement.lang = locale.lang;
  }

  #apply(e: EngineEvent) {
    switch (e.type) {
      case "item":
        this.rows[e.data.id] = toRow(e.data, this.rows[e.data.id]);
        break;
      case "removed":
        delete this.rows[e.data];
        this.selection = this.selection.filter((id) => id !== e.data);
        break;
      case "progress": {
        const histories: Record<number, number[]> = {};
        for (const p of e.data) {
          const row = this.rows[p.id];
          if (!row || row.status !== "active") continue;
          row.downloaded = p.downloaded;
          row.total = p.total;
          row.speed = p.speed;
          row.activeConnections = p.connections;
          row.segments = p.segments;
          histories[p.id] = push(this.histories[p.id], p.speed);
        }
        this.histories = histories;
        this.#sample();
        break;
      }
      case "queues":
        this.queues = e.data;
        if (this.view.kind === "queue" && !e.data.some((q) => q.id === this.view.id)) this.view = { kind: "status", id: "all" };
        break;
      case "settings":
        this.#useSettings(e.data);
        break;
      case "finished": {
        const row = this.rows[e.data.id];
        if (!row) break;
        if (e.data.ok) this.toast(t("tDone", row.fileName), "good", { label: t("open"), run: () => this.run(api.openFile(row.id)) });
        else this.toast(t("tFailed", row.fileName), "bad");
        break;
      }
      case "queueDone":
        this.dialog = { kind: "countdown", ...e.data };
        break;
    }
  }

  #sample() {
    this.#lastTick = performance.now();
    this.history = push(this.history, this.speed);
  }

  /** Lets the graph run out when no progress is reported any more. */
  #idleTick() {
    if (performance.now() - this.#lastTick > 600 && this.history.some((v) => v > 0)) this.#sample();
  }

  #offerClipboard(urls: string[]) {
    if (this.dialog) return;
    const text = urls.length === 1 ? t("tClipboard", decodeURIComponentSafe(urls[0].split(/[?#]/)[0].split("/").pop()!)) : t("tClipboardMany", urls.length);
    this.toast(text, "info", { label: t("start"), run: () => this.openAdd(urls) });
  }

  openAdd(urls: string[] = []) {
    this.dialog = { kind: "add", downloads: urls.map((url) => ({ url })) };
  }

  toast(text: string, tone: Toast["tone"] = "info", action?: Toast["action"]) {
    const id = ++this.#toast;
    this.toasts = [...this.toasts.slice(-3), { id, text, tone, action }];
    setTimeout(() => this.dismiss(id), action ? 8000 : 4500);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((x) => x.id !== id);
  }

  /** Runs a command and shows a problem instead of losing it. */
  async run<T>(p: Promise<T>): Promise<T | undefined> {
    try {
      return await p;
    } catch (e) {
      this.toast(errorText(e), "bad");
    }
  }

  change(patch: Partial<Settings>) {
    return this.run(api.setSettings({ ...$state.snapshot(this.settings), ...patch } as Settings));
  }

  toggle(rows: Row[]) {
    const running = rows.filter((r) => r.status === "active" || r.status === "queued").map((r) => r.id);
    if (running.length) return this.run(api.pause(running));
    return this.run(api.resume(rows.filter((r) => r.status !== "completed").map((r) => r.id)));
  }
}

function toRow(i: Item, old?: Row): Row {
  const active = i.status === "active";
  return { ...i, speed: active ? (old?.speed ?? 0) : 0, activeConnections: active ? (old?.activeConnections ?? 0) : 0 };
}

function push(list: number[] = [], value: number): number[] {
  return [...list.slice(-(HISTORY - 1)), value];
}

function decodeURIComponentSafe(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

export const store = new Store();

export const queueName = (q: Queue) => (q.id === "main" ? t("mainQueue") : q.name);
