// Decisions without any browser interface, shared by the background script and
// the pages, and tested on their own.
(() => {
  const DEFAULTS = { intercept: true, minSize: 512, skip: "", sites: [], always: [], noMedia: [] };

  const words = (text) => text.toLowerCase().split(/[\s,.]+/).filter(Boolean);
  const hostOf = (url) => (URL.canParse(url ?? "") ? new URL(url).hostname.toLowerCase() : "");

  /** A list entry also covers the subdomains of that host. */
  const listed = (list, host) => !!host && list.some((s) => host === s || host.endsWith(`.${s}`));

  /** Whether a download the browser has started goes to the app. */
  function catches({ url, referrer, fileName, size = -1 }, settings) {
    const s = { ...DEFAULTS, ...settings };
    const from = [referrer, url].map(hostOf);
    // "Never" wins over "always".
    if (from.some((h) => listed(s.sites, h))) return false;
    if (from.some((h) => listed(s.always, h))) return true;
    if (!s.intercept || (size >= 0 && size < s.minSize * 1024)) return false;
    const path = URL.canParse(url) ? new URL(url).pathname : "";
    const endings = [path, fileName ?? ""].map((n) => n.split(".").pop().toLowerCase());
    return !endings.some((e) => words(s.skip).includes(e));
  }

  const looksForMedia = (pageUrl, settings) => !listed({ ...DEFAULTS, ...settings }.noMedia, hostOf(pageUrl));

  /** "stream" for a playlist, "video" or "audio" for a whole file. */
  function kind(url, mime) {
    const path = URL.canParse(url) ? new URL(url).pathname : "";
    if (/mpegurl/.test(mime) || /\.m3u8$/i.test(path)) return "stream";
    const media = /^(video|audio)\//.exec(mime)?.[1];
    // Pieces of a stream are of no use on their own.
    if (!media || /mp2t|iso\.segment/.test(mime) || /\.(ts|m4s)$/i.test(path)) return null;
    return media;
  }

  /** Players ask for the same file in pieces, which is still one file. */
  function mediaKey(url) {
    const u = new URL(url);
    for (const name of ["range", "bytes", "rn", "rbuf"]) u.searchParams.delete(name);
    u.hash = "";
    return u.href;
  }

  const GENERIC = /^(index|master|playlist|manifest|video|audio|media|stream|videoplayback|chunklist[^.]*)(\.\w+)?$/i;

  /** The file name of the address, or the page title if that says nothing. */
  function mediaName(url, title, type) {
    let name = "";
    try {
      name = decodeURIComponent(new URL(url).pathname.split("/").pop() ?? "");
    } catch {
      name = "";
    }
    const extension = /\.\w{2,5}$/.exec(name)?.[0] ?? (type === "stream" ? ".m3u8" : "");
    const page = (title ?? "").replace(/[<>:"/\\|?*\x00-\x1f]+/g, " ").trim().slice(0, 100);
    if ((!name || GENERIC.test(name)) && page) return page + extension;
    return (name || `media${extension}`).slice(0, 120);
  }

  globalThis.Rules = { DEFAULTS, hostOf, listed, catches, looksForMedia, kind, mediaKey, mediaName };
})();
