import type { Component, Feed, FinishAction, Interface, Loaded, NewDownload, NewsServer, Probe, Queue, Remote, Risk, Route, Settings, StreamInfo, Update } from "./types";

export interface Backend {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<unknown>;
  pickFolder(current: string): Promise<string | null>;
  window(action: "minimize" | "toggleMaximize" | "close"): Promise<void>;
}

async function connect(): Promise<Backend> {
  // Plain browsers get a simulated engine so the UI can be developed alone.
  if (import.meta.env.DEV && (!("__TAURI_INTERNALS__" in window) || location.search.includes("mock"))) {
    return (await import("./mock")).backend;
  }
  const [core, event, win] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
    import("@tauri-apps/api/window"),
  ]);
  return {
    invoke: core.invoke,
    listen: (name, handler) => event.listen(name, (e) => handler(e.payload as never)),
    pickFolder: (current) =>
      core.invoke("plugin:dialog|open", { options: { directory: true, defaultPath: current || undefined } }),
    window: (action) => win.getCurrentWindow()[action](),
  };
}

const backend = connect();
const call = async <T = void>(command: string, args?: Record<string, unknown>) =>
  (await backend).invoke<T>(command, args);

export const api = {
  listen: async <T>(event: string, handler: (payload: T) => void) => (await backend).listen(event, handler),
  pickFolder: async (current: string) => (await backend).pickFolder(current),
  window: async (action: "minimize" | "toggleMaximize" | "close") => (await backend).window(action),
  load: () => call<Loaded>("load"),
  ready: () => call("ready"),
  probe: (download: NewDownload) => call<Probe>("probe", { download }),
  expand: (text: string) => call<string[]>("expand", { text }),
  add: (downloads: NewDownload[], start: boolean) => call<number[]>("add", { downloads, start }),
  pause: (ids: number[]) => call("pause", { ids }),
  resume: (ids: number[]) => call("resume", { ids }),
  restart: (ids: number[]) => call("restart", { ids }),
  remove: (ids: number[], deleteFiles: boolean) => call("remove", { ids, deleteFiles }),
  setUrl: (id: number, url: string) => call("set_url", { id, url }),
  configure: (id: number, speedLimit: number, connections: number | null) =>
    call("configure", { id, speedLimit, connections }),
  moveToQueue: (ids: number[], queue: string) => call("move_to_queue", { ids, queue }),
  prioritize: (ids: number[]) => call("prioritize", { ids }),
  saveQueue: (queue: Queue) => call("save_queue", { queue }),
  removeQueue: (id: string) => call("remove_queue", { id }),
  setQueueRunning: (id: string, running: boolean) => call("set_queue_running", { id, running }),
  setSettings: (settings: Settings) => call("set_settings", { settings }),
  setLogin: (id: number, username: string, password: string) => call("set_login", { id, username, password }),
  sendTo: (ids: number[], destination: string) => call("send_to", { ids, destination }),
  setSecret: (key: string, value: string) => call<string[]>("set_secret", { key, value }),
  acceptTerms: () => call("accept_terms"),
  interfaces: () => call<Interface[]>("interfaces"),
  checkRoute: (route: Route) => call<{ ip: string; tor: boolean }>("check_route", { route }),
  checkNews: (server: NewsServer, password: string | null) => call("check_news", { server, password }),
  installComponent: (id: string) => call<Component[]>("install_component", { id }),
  removeComponent: (id: string) => call<Component[]>("remove_component", { id }),
  accountInfo: (account: string) => call<{ user: string; plan: string; expires: string; downloaded: number; airlocked: number }>("account_info", { account }),
  library: (account: string) => call<Remote[]>("library", { account }),
  fetchFromLibrary: (account: string, id: string, files: number[] | null, download: NewDownload) =>
    call<number[]>("fetch_from_library", { account, id, files, download }),
  deleteFromLibrary: (account: string, id: string) => call("delete_from_library", { account, id }),
  airlock: (account: string, id: string) => call("airlock", { account, id }),
  setSeeding: (ids: number[], on: boolean) => call("set_seeding", { ids, on }),
  remoteFiles: (account: string, id: string) => call<Remote["files"]>("remote_files", { account, id }),
  editLibrary: (account: string, id: string, change: { name?: string; tags?: string[]; airlocked?: boolean }) => call("edit_library", { account, id, ...change }),
  controlLibrary: (account: string, id: string, operation: "reannounce" | "resume" | "start") => call("control_library", { account, id, operation }),
  remoteMagnet: (account: string, id: string) => call<string>("remote_magnet", { account, id }),
  remoteLink: (account: string, reference: string) => call<string>("remote_link", { account, reference }),
  isCached: (account: string, url: string, source: string | null) => call<boolean>("is_cached", { account, url, source }),
  feeds: (account: string) => call<Feed[]>("feeds", { account }),
  addFeed: (account: string, feed: Partial<Feed>) => call("add_feed", { account, feed }),
  controlFeed: (account: string, id: string, operation: "update" | "delete" | "pause" | "resume") => call("control_feed", { account, id, operation }),
  stream: (account: string, reference: string, wish: { audio?: number; subtitle?: number | null; quality?: number | null; original?: boolean }) =>
    call<StreamInfo>("stream", { account, reference, wish }),
  playExternal: (url: string) => call("play_external", { url }),
  checkReputationKey: () => call("check_reputation_key"),
  startSignIn: (provider: string) =>
    call<{ deviceCode: string; code: string; url: string; interval: number }>("start_sign_in", { provider }),
  finishSignIn: (provider: string, account: string, deviceCode: string) =>
    call<boolean>("finish_sign_in", { provider, account, deviceCode }),
  signInStorage: (destination: string) => call("sign_in_storage", { destination }),
  checkStorage: (destination: string) => call("check_storage", { destination }),
  forgetStorage: (destination: string) => call("forget_storage", { destination }),
  /** Returns why the file could be dangerous instead of opening it. */
  openFile: (id: number, confirmed = false) => call<Risk | null>("open_file", { id, confirmed }),
  openUrl: (url: string) => call("open_url", { url }),
  chooseDefaults: () => call("choose_defaults"),
  installExtension: (browser: "firefox" | "chrome") => call("install_extension", { browser }),
  checkUpdate: () => call<Update>("check_update"),
  installUpdate: () => call("install_update"),
  revealFile: (id: number) => call("reveal_file", { id }),
  finishAction: (action: FinishAction) => call("finish_action", { action }),
};
