/** Symbols from Lucide (ISC licence), drawn on a common 24 px grid. */
const files = import.meta.glob<string>(
  "/node_modules/lucide-static/icons/{plus,pause,play,folder,x,settings,search,list,arrow-down-to-line,check,triangle-alert,clock,film,music,image,file-text,archive,app-window,file,layers,gauge,pencil,minus,square,book-open,disc-3,captions,type,database,box,magnet,cloud,cloud-download,cloud-upload,shield,shield-check,shield-alert,globe,key-round,hard-drive,palette,info,lock,eye-off,refresh-cw,trash-2,download,puzzle,newspaper,external-link,upload,clapperboard,rss,tag,copy,ellipsis,chevron-down,chevron-right,sprout,sliders-horizontal,rotate-cw,route}.svg",
  { query: "?raw", import: "default", eager: true },
);

const shapes = new Map(
  Object.entries(files).map(([path, svg]) => [path.split("/").pop()!.slice(0, -4), svg.replace(/^[\s\S]*?<svg[^>]*>|<\/svg>\s*$/g, "").trim()]),
);

/** File types and other names of ours. */
const alias: Record<string, string> = {
  gear: "settings", all: "list", active: "arrow-down-to-line", alert: "triangle-alert", video: "film", audio: "music", document: "file-text",
  program: "app-window", other: "file", queue: "layers", edit: "pencil", min: "minus", max: "square", ebook: "book-open", disk: "disc-3",
  subtitle: "captions", font: "type", data: "database", model: "box", torrent: "magnet",
};

/** Some symbols are drawn off centre or at an angle; these sit straight. */
const adjust: Record<string, string> = {
  magnet: "rotate(-45 12 12)", check: "translate(0 .5)", folder: "translate(0 .5)", gauge: "translate(0 .5)",
  "cloud-download": "translate(0 -.5)", "cloud-upload": "translate(0 -.5)",
};
for (const [name, transform] of Object.entries(adjust)) shapes.set(name, `<g transform="${transform}">${shapes.get(name)}</g>`);

export const shape = (name: string) => shapes.get(alias[name] ?? name) ?? shapes.get("file")!;
