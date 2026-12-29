import type { FinishAction, Loaded, NewDownload, Probe, Queue, Settings } from "./types";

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
  newToken: () => call<string>("new_token"),
  openFile: (id: number) => call("open_file", { id }),
  revealFile: (id: number) => call("reveal_file", { id }),
  finishAction: (action: FinishAction) => call("finish_action", { action }),
};
