export type Status = "queued" | "active" | "paused" | "completed" | "failed";
export type Kind = "http" | "hls" | "torrent" | "usenet" | "video" | "remote";
export type FinishAction = "none" | "exit" | "sleep" | "shutdown";
export type Route = "direct" | "vpn" | "proxy" | "tor";
export type Stage = "transfer" | "connecting" | "cloud" | "verifying" | "repairing" | "extracting" | "scanning" | "converting" | "uploading";
export type Risk = "program" | "disguised" | "flagged";

export interface SeedRule {
  mode: "never" | "ratio" | "time" | "always";
  ratio: number;
  hours: number;
}

export interface VideoOptions {
  quality: string;
  container: "auto" | "mp4" | "mkv";
  audio: string;
  subtitles: boolean;
  languages: string;
  metadata: boolean;
}

export interface SeedProgress {
  id: number;
  speed: number;
  uploaded: number;
  peers: number;
}

export interface Failure {
  code: string;
  message: string;
}

export interface Segment {
  start: number;
  pos: number;
  end: number;
}

export interface FileEntry {
  path: string;
  size: number;
  done: number;
  selected: boolean;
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
  route: Route | null;
  account: string | null;
  keep: boolean;
  upload: string | null;
  files: FileEntry[];
  uploaded: number;
  scan: "clean" | "threat" | "unknown" | null;
  report: { flagged: number; total: number; hash: string } | null;
  seeding: boolean;
  video: VideoOptions | null;
  moved: boolean;
  incognito: boolean;
  error: Failure | null;
  addedAt: number;
  completedAt: number | null;
  stage: Stage;
}

/** An item plus what only exists while it is running. */
export interface Row extends Item {
  speed: number;
  uploadSpeed: number;
  activeConnections: number;
  /** Progress of the current stage in percent. */
  percent: number | null;
}

export interface Progress {
  id: number;
  downloaded: number;
  total: number | null;
  speed: number;
  connections: number;
  segments: Segment[];
  stage: Stage;
  uploadSpeed: number;
  uploaded: number;
  percent: number | null;
  files: number[];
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
  name: string;
  extensions: string[];
  dir: string;
  ownDir: boolean;
  connections: number | null;
  speedLimit: number;
  queue: string | null;
  route: Route | null;
  scan: boolean;
  after: "none" | "open" | "reveal" | "extract";
  browser: "default" | "ask" | "start" | "ignore";
  upload: string | null;
}

export interface NewsServer {
  id: string;
  host: string;
  port: number;
  tls: boolean;
  username: string;
  connections: number;
  backup: boolean;
  enabled: boolean;
}

export interface Account {
  id: string;
  provider: string;
  name: string;
  links: boolean;
}

export interface Destination {
  id: string;
  name: string;
  kind: string;
  path: string;
  deleteLocal: boolean;
}

export interface Settings {
  version: number;
  downloadDir: string;
  useCategoryDirs: boolean;
  categories: Category[];
  maxActive: number;
  connections: number;
  retries: number;
  limitEnabled: boolean;
  speedLimit: number;
  userAgent: string;
  route: Route;
  p2pRoute: Route;
  useSystemProxy: boolean;
  proxyUrl: string;
  vpnInterface: string;
  torrent: { dht: boolean; upload: boolean; uploadLimit: number; peers: number; seed: SeedRule; seedSites: { host: string; rule: SeedRule }[]; maxSeeding: number };
  usenet: { servers: NewsServer[]; repair: boolean; extract: boolean; cleanup: boolean };
  accounts: Account[];
  destinations: Destination[];
  scan: "off" | "selected" | "all";
  reputation: "off" | "lookup" | "upload";
  video: VideoOptions;
  cloudFirst: string;
  cloudKeep: boolean;
  privacy: {
    httpsOnly: boolean;
    sendReferrer: boolean;
    stripTracking: boolean;
    historyDays: number;
    clearOnExit: boolean;
    privateNotifications: boolean;
    warnRisky: boolean;
  };
  consent: { version: number; at: number };
  watchClipboard: boolean;
  notifications: boolean;
  closeToTray: boolean;
  autostart: boolean;
  autoUpdate: boolean;
  theme: "system" | "light" | "dark";
  accent: string;
  effects: "full" | "reduced" | "off";
  mascot: boolean;
  language: "de" | "en";
  browserIntegration: boolean;
  confirmBrowser: boolean;
  welcomed: boolean;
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
  source?: string | null;
  select?: number[] | null;
  route?: Route | null;
  account?: string | null;
  keep?: boolean;
  airlock?: boolean;
  upload?: string | null;
  incognito?: boolean;
  video?: VideoOptions | null;
  seed?: SeedRule | null;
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
  files: FileEntry[];
  source: string | null;
  page: boolean;
  video: { title: string; size: number | null; heights: number[]; entries: { url: string; title: string }[] } | null;
}

export interface Provider {
  id: string;
  name: string;
  keyUrl: string;
  torrents: boolean;
  usenet: boolean;
  links: boolean;
  web: boolean;
  library: boolean;
  airlock: boolean;
  signIn: boolean;
  manage: boolean;
}

export interface Service {
  id: string;
  name: string;
  fields: { key: string; secret: boolean; optional: boolean }[];
}

export interface Component {
  id: string;
  name: string;
  version: string;
  publisher: string;
  license: string;
  url: string;
  size: number;
  installed: boolean;
  external: boolean;
}

export interface Remote {
  id: string;
  name: string;
  size: number;
  progress: number;
  speed: number;
  ready: boolean;
  failed: boolean;
  airlocked: boolean;
  queued: boolean;
  tags: string[];
  state: string;
  files: { path: string; size: number; reference: string }[];
}

export interface Feed {
  id: string;
  name: string;
  url: string;
  kind: string;
  minutes: number;
  paused: boolean;
}

export interface StreamInfo {
  url: string;
  playlist: boolean;
  original: boolean;
  audios: string[];
  subtitles: string[];
}

export interface Interface {
  name: string;
  description: string;
  /** Looks like a VPN adapter. */
  tunnel: boolean;
  up: boolean;
}

export interface Update {
  version: string | null;
  notes: string;
  ready: boolean;
  portable: boolean;
}

export interface Loaded {
  items: Item[];
  queues: Queue[];
  settings: Settings;
  secrets: string[];
  version: string;
  consentVersion: number;
  hasScanner: boolean;
  providers: Provider[];
  services: Service[];
  components: Component[];
  update: Update;
}

export type EngineEvent =
  | { type: "item"; data: Item }
  | { type: "removed"; data: number }
  | { type: "progress"; data: Progress[] }
  | { type: "seeds"; data: SeedProgress[] }
  | { type: "signInPage"; data: string }
  | { type: "queues"; data: Queue[] }
  | { type: "settings"; data: Settings }
  | { type: "finished"; data: { id: number; ok: boolean } }
  | { type: "queueDone"; data: { queue: string; action: FinishAction } }
  | { type: "component"; data: { id: string; received: number; done: boolean; error: Failure | null } };
