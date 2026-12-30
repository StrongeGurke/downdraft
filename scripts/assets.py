"""Builds the offline data that is part of the program.

  uv run --with resvg-py --with pillow python scripts/assets.py <folder>

<folder> holds the unpacked npm packages `flag-icons` (MIT), `simple-icons`
(CC0-1.0) and `@ip-location-db/geo-whois-asn-country` (CC BY 4.0, NRO), each
with its `package` folder.
"""
import glob, io, json, os, re, struct, sys

src = sys.argv[1]
root = os.path.join(os.path.dirname(__file__), "..", "crates")


def package(name):
    return glob.glob(os.path.join(src, f"*{name}*", "package"))[0]


# ---- country of an address: starts of ranges and an index into the codes
codes = ["??"]


def ranges(path, shift):
    """Ranges with equal neighbours merged; gaps belong to nobody."""
    out, end = [], 0
    for line in open(path, encoding="ascii"):
        a, b, c = line.strip().split(",")
        a, b = int(a), int(b) + 1
        if c not in codes:
            codes.append(c)
        a, b = a >> shift, (b + (1 << shift) - 1) >> shift
        a = max(a, end)
        if a >= b:
            continue
        for start, code in ((end, 0), (a, codes.index(c))) if a > end else ((a, codes.index(c)),):
            if not out or out[-1][1] != code:
                out.append((start, code))
        end = b
    out.append((end, 0))
    return out


geo = package("geo-whois-asn-country")
v4 = ranges(os.path.join(geo, "geo-whois-asn-country-ipv4-num.csv"), 0)
# Networks are never smaller than /64 there, the rest identifies a device.
v6 = ranges(os.path.join(geo, "geo-whois-asn-country-ipv6-num.csv"), 64)
v4 = [r for r in v4 if r[0] < 1 << 32]
v6 = [r for r in v6 if r[0] < 1 << 64]
with open(os.path.join(root, "engine", "assets", "geo.bin"), "wb") as f:
    f.write(struct.pack("<III", len(codes), len(v4), len(v6)))
    f.write("".join(codes).encode())
    f.write(struct.pack(f"<{len(v4)}I", *(r[0] for r in v4)))
    f.write(bytes(r[1] for r in v4))
    f.write(struct.pack(f"<{len(v6)}Q", *(r[0] for r in v6)))
    f.write(bytes(r[1] for r in v6))
    print("geo.bin", f.tell(), "bytes,", len(codes), "countries,", len(v4), "+", len(v6), "ranges")

# ---- flags in one picture, sixteen in a row
import resvg_py
from PIL import Image

W, H = 40, 30
flags = [c for c in sorted(codes[1:]) if os.path.exists(os.path.join(package("flag-icons"), "flags", "4x3", c.lower() + ".svg"))]
sheet = Image.new("RGBA", (16 * W, (len(flags) + 15) // 16 * H))
for i, c in enumerate(flags):
    svg = open(os.path.join(package("flag-icons"), "flags", "4x3", c.lower() + ".svg"), encoding="utf-8").read()
    png = resvg_py.svg_to_bytes(svg_string=svg, width=W * 4)
    sheet.paste(Image.open(io.BytesIO(bytes(png))).convert("RGBA").resize((W, H), Image.LANCZOS), (i % 16 * W, i // 16 * H))
ui = os.path.join(root, "ui", "assets")
sheet.quantize(255, method=Image.Quantize.FASTOCTREE).save(os.path.join(ui, "flags.png"), optimize=True)
open(os.path.join(ui, "flags.txt"), "w").write("".join(flags))
print("flags.png", os.path.getsize(os.path.join(ui, "flags.png")), "bytes,", len(flags), "flags")

# ---- logos of well-known sources
SITES = """youtube=youtube.com,youtu.be,youtube-nocookie.com youtubemusic=music.youtube.com vimeo=vimeo.com twitch=twitch.tv,clips.twitch.tv
soundcloud=soundcloud.com bandcamp=bandcamp.com dailymotion=dailymotion.com,dai.ly tiktok=tiktok.com instagram=instagram.com
facebook=facebook.com,fb.watch x=x.com,twitter.com,twimg.com reddit=reddit.com,redd.it,redditmedia.com bluesky=bsky.app threads=threads.net,threads.com
mastodon=mastodon.social peertube=joinpeertube.org bilibili=bilibili.com,b23.tv niconico=nicovideo.jp,nico.ms odysee=odysee.com rumble=rumble.com
kick=kick.com mixcloud=mixcloud.com deezer=deezer.com tidal=tidal.com spotify=spotify.com ted=ted.com coursera=coursera.org udemy=udemy.com
khanacademy=khanacademy.org zdf=zdf.de crunchyroll=crunchyroll.com netflix=netflix.com imdb=imdb.com vk=vk.com,vkvideo.ru
tumblr=tumblr.com pinterest=pinterest.com,pinimg.com flickr=flickr.com,staticflickr.com imgur=imgur.com unsplash=unsplash.com pexels=pexels.com
pixabay=pixabay.com deviantart=deviantart.com artstation=artstation.com patreon=patreon.com substack=substack.com medium=medium.com
theguardian=theguardian.com cnn=cnn.com nasa=nasa.gov github=github.com,githubusercontent.com,github.io,ghcr.io gitlab=gitlab.com,gitlab.io
bitbucket=bitbucket.org codeberg=codeberg.org sourceforge=sourceforge.net,sf.net huggingface=huggingface.co,hf.co kaggle=kaggle.com
docker=docker.com,docker.io npm=npmjs.com,npmjs.org pypi=pypi.org,pythonhosted.org python=python.org rust=rust-lang.org,crates.io nodedotjs=nodejs.org
stackoverflow=stackoverflow.com archlinux=archlinux.org ubuntu=ubuntu.com,launchpad.net debian=debian.org fedora=fedoraproject.org
linuxmint=linuxmint.com manjaro=manjaro.org opensuse=opensuse.org nixos=nixos.org gentoo=gentoo.org kalilinux=kali.org freebsd=freebsd.org
raspberrypi=raspberrypi.com,raspberrypi.org internetarchive=archive.org wikipedia=wikipedia.org wikimediacommons=wikimedia.org
archiveofourown=archiveofourown.org openstreetmap=openstreetmap.org,geofabrik.de arxiv=arxiv.org zenodo=zenodo.org orcid=orcid.org
mozilla=mozilla.org,mozilla.net firefoxbrowser=firefox.com googlechrome=chrome.com googledrive=drive.google.com,drive.usercontent.google.com
dropbox=dropbox.com,dropboxusercontent.com mega=mega.nz,mega.io mediafire=mediafire.com box=box.com nextcloud=nextcloud.com proton=proton.me
protondrive=drive.proton.me backblaze=backblaze.com,backblazeb2.com blender=blender.org vlcmediaplayer=videolan.org libreoffice=libreoffice.org,documentfoundation.org
gimp=gimp.org inkscape=inkscape.org krita=krita.org obsstudio=obsproject.com audacity=audacityteam.org qbittorrent=qbittorrent.org
torproject=torproject.org rclone=rclone.org 7zip=7-zip.org nvidia=nvidia.com amd=amd.com intel=intel.com apple=apple.com,cdn-apple.com
android=android.com steam=steampowered.com,steamcommunity.com,steamstatic.com epicgames=epicgames.com gogdotcom=gog.com itchdotio=itch.io
discord=discord.com,discordapp.com,discordapp.net telegram=telegram.org,t.me plex=plex.tv jellyfin=jellyfin.org kodi=kodi.tv notion=notion.so figma=figma.com
myanimelist=myanimelist.net anilist=anilist.co letterboxd=letterboxd.com"""
icons = package("simple-icons")
data = json.load(open(glob.glob(os.path.join(icons, "**", "simple-icons.json"), recursive=True)[0], encoding="utf-8"))
data = data["icons"] if isinstance(data, dict) else data
plain = lambda t: re.sub(r"[^a-z0-9]", "", t.lower().replace("+", "plus").replace(".", "dot").replace("&", "and"))
colors = {i.get("slug") or plain(i["title"]): i["hex"] for i in data}
rows = []
for entry in SITES.split():
    slug, hosts = entry.split("=")
    svg = open(os.path.join(icons, "icons", slug + ".svg"), encoding="utf-8").read()
    rows.append("\t".join([slug, colors[slug], hosts, re.search(r'<path d="([^"]+)"', svg).group(1)]))
open(os.path.join(ui, "logos.tsv"), "w", encoding="utf-8", newline="\n").write("\n".join(rows))
print("logos.tsv", os.path.getsize(os.path.join(ui, "logos.tsv")), "bytes,", len(rows), "logos")
