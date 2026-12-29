export type Status = "queued" | "active" | "paused" | "completed" | "failed";
export type Kind = "http" | "hls";
export type FinishAction = "none" | "exit" | "sleep" | "shutdown";

export interface Segment {
  start: number;
  pos: number;
  end: number;
}

export interface Item {
  id: number;
  url: string;
  referer: string | null;
  fileName: string;
  dir: string;
  category: string;
  queue: string;
  kind: Kind;
  status: Status;
  total: number | null;
  downloaded: number;
  resumable: boolean | null;
  segments: Segment[];
  connections: number | null;
  speedLimit: number;
  checksum: string | null;
  error: { code: string; message: string } | null;
  addedAt: number;
  completedAt: number | null;
}

/** An item plus what only exists while it is running. */
export interface Row extends Item {
  speed: number;
  activeConnections: number;
}

export interface Progress {
  id: number;
  downloaded: number;
  total: number | null;
  speed: number;
  connections: number;
  segments: Segment[];
}

export interface Queue {
  id: string;
  name: string;
  running: boolean;
  maxActive: number;
  schedule: { enabled: boolean; start: string; stop: string | null; days: boolean[] };
  onFinish: FinishAction;
}

export interface Category {
  id: string;
  extensions: string[];
  dir: string;
}

export interface Settings {
  downloadDir: string;
  useCategoryDirs: boolean;
  categories: Category[];
  maxActive: number;
  connections: number;
  retries: number;
  limitEnabled: boolean;
  speedLimit: number;
  userAgent: string;
  proxyMode: "system" | "none" | "manual";
  proxyUrl: string;
  watchClipboard: boolean;
  notifications: boolean;
  closeToTray: boolean;
  autostart: boolean;
  theme: "system" | "light" | "dark";
  accent: string;
  language: "system" | "de" | "en";
  browserIntegration: boolean;
  browserPort: number;
  browserToken: string;
  confirmBrowser: boolean;
}

export interface NewDownload {
  url: string;
  referer?: string | null;
  userAgent?: string | null;
  fileName?: string | null;
  dir?: string | null;
  queue?: string | null;
  connections?: number | null;
  speedLimit?: number;
  checksum?: string | null;
  username?: string;
  password?: string;
  cookie?: string;
  headers?: [string, string][];
}

export interface Probe {
  fileName: string;
  total: number | null;
  resumable: boolean;
  kind: Kind;
  category: string;
  dir: string;
  duplicate: number | null;
}

export interface Loaded {
  items: Item[];
  queues: Queue[];
  settings: Settings;
  version: string;
  systemGerman: boolean;
}

export type EngineEvent =
  | { type: "item"; data: Item }
  | { type: "removed"; data: number }
  | { type: "progress"; data: Progress[] }
  | { type: "queues"; data: Queue[] }
  | { type: "settings"; data: Settings }
  | { type: "finished"; data: { id: number; ok: boolean } }
  | { type: "queueDone"; data: { queue: string; action: FinishAction } };

export interface Failure {
  code: string;
  message: string;
}
