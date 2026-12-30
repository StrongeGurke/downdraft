import { api } from "./api";
import { linkName } from "./format";
import { errorText, locale, t } from "./i18n.svelte";
import type { Account, Component, EngineEvent, FinishAction, Item, NewDownload, Provider, Queue, Risk, Row, SeedProgress, Service, Settings, Update } from "./types";

/** Seconds the graph shows. */
export const HISTORY = 60;

export type View = { kind: "status"; id: "all" | "active" | "unfinished" | "completed" | "failed" } | { kind: "category" | "queue" | "cloud"; id: string };
export type Dialog =
  | { kind: "add"; downloads: NewDownload[] }
  | { kind: "settings"; tab?: string }
  | { kind: "welcome" }
  | { kind: "component"; id: string; then?: () => void }
  | { kind: "risk"; id: number; risk: Risk }
  | { kind: "password"; id: number }
  | { kind: "cloudDelete"; account: string; id: string; name: string; then: () => void }
  | { kind: "queue"; queue: Queue | null }
  | { kind: "remove"; ids: number[] }
  | { kind: "url"; id: number }
  | { kind: "player"; account: string; name: string; reference: string }
  | { kind: "rename"; account: string; id: string; name: string; tags: string[]; then: () => void }
  | { kind: "feeds"; account: string }
  | { kind: "countdown"; queue: string; action: FinishAction };

export interface Toast {
  id: number;
  text: string;
  tone: "info" | "good" | "bad";
  life: number;
  action?: { label: string; run: () => void };
}

class Store {
  ready = $state(false);
  rows = $state<Record<number, Row>>({});
  queues = $state<Queue[]>([]);
  settings = $state<Settings>(null!);
  version = $state("");
  /** Names of stored keys and passwords; their values never get here. */
  secrets = $state<string[]>([]);
  providers = $state.raw<Provider[]>([]);
  services = $state.raw<Service[]>([]);
  components = $state<Component[]>([]);
  hasScanner = $state(true);
  update = $state<Update>({ version: null, notes: "", ready: false, portable: false });
  /** Received bytes of components that are being installed. */
  installing = $state<Record<string, number>>({});
  /** Torrents that are being shared right now. */
  seeds = $state.raw<Record<number, SeedProgress>>({});
  /** The island is open. */
  island = $state(false);
  dropping = $state(false);
  /** Where to sign in, in case the browser did not open. */
  signInPage = $state("");
  view = $state<View>({ kind: "status", id: "all" });
  query = $state("");
  selection = $state<number[]>([]);
  details = $state(false);
  dialog = $state<Dialog | null>(null);
  toasts = $state<Toast[]>([]);
  /** The terms are shown on top of whatever is open. */
  asking = $state(false);
  /** Total speed samples, newest last. Replaced as a whole on every tick. */
  history = $state.raw<number[]>(Array(HISTORY).fill(0));
  /** Bytes written per second, next to the ones received. */
  disk = $state.raw<number[]>(Array(HISTORY).fill(0));
  peak = $state(0);
  /** Speed and the like as shown: they change once per second and rest in between. */
  now = $state.raw({ speed: 0, disk: 0, up: 0 });
  histories = $state.raw<Record<number, number[]>>({});

  #consentVersion = 1;
  #asked: ((agreed: boolean) => void) | null = null;
  #written = 0;
  #toast = 0;

  all = $derived(Object.values(this.rows));
  active = $derived(this.all.filter((r) => r.status === "active"));
  speed = $derived(this.active.reduce((sum, r) => sum + r.speed, 0));
  uploadSpeed = $derived(this.active.reduce((sum, r) => sum + r.uploadSpeed, 0) + Object.values(this.seeds).reduce((sum, s) => sum + s.speed, 0));
  seeding = $derived(this.all.filter((r) => r.seeding && r.status === "completed"));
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
    if (v.kind === "cloud") return false;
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
      api.listen<Update>("update", (u) => (this.update = u)),
      api.listen("added", () => this.toast(t("tStarted"), "good")),
    ]);
    setInterval(() => this.#sample(), 1000);
    this.ready = true;
    if (!this.settings.welcomed) this.dialog = { kind: "welcome" };
  }

  async #load() {
    const d = await api.load();
    this.rows = Object.fromEntries(d.items.map((i) => [i.id, toRow(i, this.rows[i.id])]));
    this.queues = d.queues;
    this.version = d.version;
    this.secrets = d.secrets;
    this.providers = d.providers;
    this.services = d.services;
    this.components = d.components;
    this.hasScanner = d.hasScanner;
    this.update = d.update;
    this.#consentVersion = d.consentVersion;
    this.#useSettings(d.settings);
  }

  #useSettings(s: Settings) {
    this.settings = s;
    locale.lang = s.language === "de" ? "de" : "en";
    document.documentElement.lang = locale.lang;
    document.documentElement.dataset.effects = s.effects;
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
        for (const p of e.data) {
          const row = this.rows[p.id];
          if (!row || row.status !== "active") continue;
          // Checked data jumps ahead without having been written.
          if (p.stage === "transfer") this.#written += Math.min(p.speed, Math.max(0, p.downloaded - row.downloaded));
          row.downloaded = p.downloaded;
          row.total = p.total;
          row.speed = p.speed;
          row.activeConnections = p.connections;
          row.segments = p.segments;
          row.stage = p.stage;
          row.percent = p.percent;
          row.uploadSpeed = p.uploadSpeed;
          row.uploaded = p.uploaded;
          if (p.files.length === row.files.length) p.files.forEach((done, i) => (row.files[i].done = done));
        }
        break;
      }
      case "seeds":
        this.seeds = Object.fromEntries(e.data.map((s) => [s.id, s]));
        for (const s of e.data) if (this.rows[s.id]) this.rows[s.id].uploaded = s.uploaded;
        break;
      case "signInPage":
        this.signInPage = e.data;
        this.toast(t("tSignIn"), "info", { label: t("openPage"), run: () => this.run(api.openUrl(e.data)) });
        break;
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
        if (e.data.ok) {
          const here = !row.moved && row.kind !== "remote";
          this.toast(t("tDone", row.fileName), "good", here ? { label: t("open"), run: () => this.open(row.id) } : undefined);
        } else this.toast(t("tFailed", row.fileName), "bad", this.remedy(row));
        break;
      }
      case "component": {
        const { id, received, done } = e.data;
        if (done) delete this.installing[id];
        else this.installing[id] = received;
        break;
      }
      case "queueDone":
        this.dialog = { kind: "countdown", ...e.data };
        break;
    }
  }

  #sample() {
    const [disk, up] = [this.#written, this.uploadSpeed];
    this.#written = 0;
    if (!this.active.length) this.peak = 0;
    // Nothing to draw while nothing happens.
    if (!this.speed && !disk && !up && !this.now.up && !this.history.some((v) => v)) return;
    this.now = { speed: this.speed, disk, up };
    this.peak = Math.max(this.peak, this.speed);
    this.history = push(this.history, this.speed);
    this.disk = push(this.disk, disk);
    const histories: Record<number, number[]> = {};
    for (const r of this.active) histories[r.id] = push(this.histories[r.id], r.speed);
    this.histories = histories;
  }

  #offerClipboard(urls: string[]) {
    if (this.dialog) return;
    const text = urls.length === 1 ? t("tClipboard", linkName(urls[0])) : t("tClipboardMany", urls.length);
    this.toast(text, "info", { label: t("start"), run: () => this.openAdd(urls) });
  }

  /** What the user can do about a failure, if there is something. */
  remedy(row: Row): Toast["action"] {
    const again = () => this.run(api.resume([row.id]));
    const code = row.error?.code;
    if (code === "missing") {
      const id = this.components.find((c) => row.error!.message.endsWith(` ${c.id}`))?.id;
      return id ? { label: t("install"), run: () => (this.dialog = { kind: "component", id, then: again }) } : undefined;
    }
    if (code === "consent") return { label: t("review"), run: async () => (await this.consent()) && again() };
    if (code === "unprotected") return { label: t("settings"), run: () => (this.dialog = { kind: "settings", tab: "network" }) };
    if (code === "auth" || (code === "invalid" && /password/.test(row.error!.message))) return { label: t("password"), run: () => (this.dialog = { kind: "password", id: row.id }) };
    if (code === "expired" && row.kind !== "remote") return { label: t("changeUrl"), run: () => (this.dialog = { kind: "url", id: row.id }) };
  }

  get consented() {
    return this.settings.consent.version >= this.#consentVersion;
  }

  /** Shows the terms for torrents and Usenet once. */
  async consent(): Promise<boolean> {
    if (this.consented) return true;
    this.#asked?.(false);
    this.asking = true;
    const agreed = await new Promise<boolean>((done) => (this.#asked = done));
    this.asking = false;
    if (agreed) await this.run(api.acceptTerms());
    return agreed;
  }

  answer(agreed: boolean) {
    this.#asked?.(agreed);
    this.#asked = null;
  }

  /** Opens a finished download, after a warning if it could do harm. */
  async open(id: number) {
    const risk = await this.run(api.openFile(id));
    if (risk) this.dialog = { kind: "risk", id, risk };
  }

  async setSecret(key: string, value: string) {
    const names = await this.run(api.setSecret(key, value));
    if (names) this.secrets = names;
    return !!names;
  }

  provider(account: Account | string | null | undefined): Provider | undefined {
    const a = typeof account === "string" ? this.settings.accounts.find((x) => x.id === account) : account;
    return a ? this.providers.find((p) => p.id === a.provider) : undefined;
  }

  openAdd(urls: string[] = []) {
    this.dialog = { kind: "add", downloads: urls.map((url) => ({ url })) };
  }

  toast(text: string, tone: Toast["tone"] = "info", action?: Toast["action"]) {
    this.toasts = [...this.toasts.slice(-4), { id: ++this.#toast, text, tone, action, life: action ? 7000 : 3200 }];
    if (this.toasts.length === 1) this.#show();
  }

  #timer = 0;
  /** The island shows one message after the other. */
  #show() {
    clearTimeout(this.#timer);
    const first = this.toasts[0];
    if (first) this.#timer = window.setTimeout(() => this.dismiss(first.id), this.toasts.length > 1 ? Math.min(first.life, 2600) : first.life);
  }

  dismiss(id: number) {
    const current = this.toasts[0]?.id === id;
    this.toasts = this.toasts.filter((x) => x.id !== id);
    if (current) this.#show();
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
  const keep = active && old;
  return {
    ...i,
    speed: keep ? old.speed : 0,
    uploadSpeed: keep ? old.uploadSpeed : 0,
    activeConnections: keep ? old.activeConnections : 0,
    percent: keep ? old.percent : null,
  };
}

function push(list: number[] = [], value: number): number[] {
  return [...list.slice(-(HISTORY - 1)), value];
}

export const store = new Store();

/** Reads a number field and puts a corrected value back into it. */
export function int(e: Event, min: number, max: number): number {
  const el = e.currentTarget as HTMLInputElement;
  const value = Math.min(max, Math.max(min, Math.round(el.valueAsNumber || min)));
  el.value = String(value);
  return value;
}

/** Built-in types are translated, own ones carry their name. */
export const typeName = (id: string) => store.settings.categories.find((c) => c.id === id)?.name || t(id as never);

export const accountName = (a: Account) => a.name || store.provider(a)?.name || a.provider;

export const queueName = (q: Queue) => (q.id === "main" ? t("mainQueue") : q.name);
