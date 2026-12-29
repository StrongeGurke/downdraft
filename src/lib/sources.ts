import type { NewDownload } from "./types";

const NAME = /\.(torrent|nzb)$/i;

/** Turns torrent and NZB files into downloads and ignores everything else. */
export async function readSources(files: File[]): Promise<NewDownload[]> {
  const read = async (f: File): Promise<NewDownload> => {
    const bytes = new Uint8Array(await f.arrayBuffer());
    let binary = "";
    for (let i = 0; i < bytes.length; i += 32768) binary += String.fromCharCode(...bytes.subarray(i, i + 32768));
    return { url: "", source: btoa(binary), fileName: f.name.replace(NAME, "") };
  };
  return Promise.all(files.filter((f) => NAME.test(f.name) && f.size < 32 * 1024 * 1024).map(read));
}
