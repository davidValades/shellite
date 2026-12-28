"""Build the Shellite README loop from real private-desktop captures and demo-only UI layers."""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess as sp
import tempfile
from functools import lru_cache

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/demo"
LAYERS = OUT / "layers"
TAKE = OUT / "last-capture.txt"
SIZE = (1280, 720)
FPS = 15
DURATION = 25
MP4 = OUT / "shellite.mp4"
GIF = ROOT / "docs/images/shellite-demo.gif"


def capture():
    for args in (["-p", "smooth-shell"], ["--manifest-path", "files/Cargo.toml", "-p", "rust-explorer"],
                 ["-p", "smooth-platform", "--example", "verify_repos"]):
        sp.run(["cargo", "build", "--locked", *args], cwd=ROOT, check=True)
    env = os.environ.copy()
    env.pop("SHELLITE_REPOS", None)
    env.pop("SHELLITE_OPENED", None)
    work = Path(tempfile.mkdtemp(prefix="take-", dir=OUT))
    sp.run([ROOT / "target/debug/examples/verify_repos.exe",
            ROOT / "files/target/debug/rust-explorer.exe", "--demo"], cwd=work, env=env, check=True)
    shell(ROOT / "target/debug/shellite.exe")
    TAKE.write_text(work.name, encoding="utf-8")


def shell(exe):
    def render(*args):
        sp.run([exe, "--render", *args, "es"], cwd=OUT, check=True)
    render("layers", LAYERS, "bar", "start", "search:a", "search:adm", "search:administrador", "accent=#73b7ff")
    render("close-motion", LAYERS, "scale=2")
    for mode in ("tasks", "tasks-performance"):
        render(mode, OUT / (mode + ".png"))


def wallpaper():
    # A quiet, synthetic desktop. No wallpaper, app icons or windows from the user's session.
    im = Image.new("RGB", SIZE)
    pixels = []
    for y in range(im.height):
        v = y / im.height
        for x in range(im.width):
            u = x / im.width
            light = math.exp(-((u-.75)**2 + (v-.18)**2)*4)
            r, g, b = 8+24*light, 16+39*light, 44+86*light
            for i, (height, wave, hue) in enumerate((
                    (.30, .30, (85, 100, 242)), (.40, .27, (32, 178, 251)),
                    (.54, .23, (53, 117, 244)), (.63, .22, (104, 92, 238)),
                    (.78, .18, (28, 132, 243)))):
                d = v-height-wave*math.cos(4.95*u-1.6+i*.44)-.19*u
                if d < 0:
                    continue
                a = (.55+.45*math.cos(u*4+i*1.6))*math.exp(-d*7)
                rim = math.exp(-d*82)
                r = 9+hue[0]*(a+.16*rim)+8*rim
                g = 16+hue[1]*(a+.16*rim)+12*rim
                b = 43+hue[2]*(a+.14*rim)
            pixels.append(tuple(min(255, int(c)) for c in (r, g, b)))
    im.putdata(pixels)
    return im.filter(ImageFilter.GaussianBlur(1.25))


def mask(size, radius):
    w, h = size
    im = Image.new("L", (w*3, h*3))
    ImageDraw.Draw(im).rounded_rectangle((0, 0, w*3-1, h*3-1), radius*3, fill=255)
    return im.resize(size, Image.Resampling.LANCZOS)


def glass(name):
    meta = layers[name]
    pane = Image.open(LAYERS / meta["file"]).convert("RGBA")
    for icon in meta["sprites"]:
        x, y, w, h = map(round, icon["at"])
        tile = Image.open(LAYERS / icon["file"]).convert("RGBA")
        pane.alpha_composite(tile.resize((w, h), Image.Resampling.LANCZOS), (x, y))
    card = Image.new("RGBA", pane.size, (20, 25, 45, 237))
    card.alpha_composite(pane)
    return card, round(meta["radius"])


def tile(im, pos, pane, radius, opacity=1):
    x, y = pos
    shape = mask(pane.size, radius)
    shade = Image.new("L", im.size)
    shade.paste(shape, (x, y+7))
    shade = shade.filter(ImageFilter.GaussianBlur(14)).point(lambda p: p*.52*opacity)
    im.paste((0, 2, 15), mask=shade)
    pane = pane.copy()
    edge = Image.new("RGBA", pane.size)
    ImageDraw.Draw(edge).rounded_rectangle((0, 0, pane.width-1, pane.height-1), radius, outline=(209, 229, 255, 50))
    pane.alpha_composite(edge)
    pane.putalpha(Image.composite(pane.getchannel("A"), Image.new("L", pane.size), shape).point(lambda p: p*opacity))
    im.paste(pane, pos, pane)


def desktop():
    im = wallpaper()
    items = ["cpu", "memory", "disk", "apps", "status", "showdesktop"]
    panes = [glass("bar/" + k) for k in items]
    x = (SIZE[0] - sum(p.width for p, _ in panes) - (len(panes)-1)*9)//2
    for name, (pane, radius) in zip(items, panes):
        anchors[name] = x
        tile(im, (x, 666), pane, radius)
        x += pane.width+9
    return im


def pointer():
    arrow = Image.new("RGBA", (112, 140))
    poly = [(10, 7), (10, 106), (35, 83), (56, 128), (74, 120), (53, 76), (88, 76)]
    draw = ImageDraw.Draw(arrow)
    draw.polygon(poly, "white")
    draw.line(poly+[poly[0]], "#060d23", 6, joint="curve")
    return arrow.resize((26, 32), Image.Resampling.LANCZOS)


@lru_cache(maxsize=12)
def panel(name):
    if name == "menu":
        im, radius = panel("target")
        im = im.copy()
        popup = Image.open(SHOTS / "menu.png").convert("RGB").convert("RGBA")
        tile(im, (750, 150), popup, 10)
        return im, radius
    if name.startswith("hover"):
        pos = int(name[-1])
        pane, radius = panel("tasks-performance")
        pane = pane.copy()
        cross = Image.open(LAYERS / f"close{pos}.png").convert("RGBA")
        pane.alpha_composite(cross.resize((27, 27), Image.Resampling.LANCZOS), (739, 12))
        return pane, radius
    if name.startswith("tasks"):
        return Image.open(OUT / (name+".png")).convert("RGBA").resize((786, 620), Image.Resampling.LANCZOS), 18
    if name in layers:
        return glass(name)
    # Keep only the explorer client. Title, breadcrumb and status contain the temporary path.
    im = Image.open(SHOTS / (name+".png")).convert("RGB")
    if im.size != (1120, 760):
        raise ValueError(f"{name}: expected 1120x760 at 100%, got {im.size}")
    pane = im.crop((8, 119, 1112, 727)).convert("RGBA")
    return pane, 13


def ease(x):
    x = max(0, min(1, x))
    return x*x*(3-2*x)


@lru_cache(maxsize=3)
def scene(name, progress=1.0):
    im = base.copy()
    if name:
        pane, radius = panel(name)
        off = round(27*(1-progress))
        tile(im, ((1280-pane.width)//2, (660-pane.height)//2+off), pane, radius, progress)
    return im


def timeline():
    # Times refer to the first frame after the indicated action, in seconds.
    shots = [(0, None), (1.4, "repos"), (3.1, "folder"), (4.6, "history"),
             (6.2, "filter"), (7.4, "history"), (8.2, "marked"), (8.9, "menu"),
             (10.4, "unified"), (11.6, "split"), (13.4, "file"), (14.6, "changes")]
    shots += [(15.1+i*.13, "typing"+str(i)) for i in range(7)]
    shots += [(17.2, "reader"), (19, None), (19.27, "start"), (20.2, "search:a"),
              (20.4, "search:adm"), (20.66, "search:administrador"), (21.6, "tasks"),
              (22.73, "tasks-performance")]
    shots += [(23.94+i/FPS, "hover"+str(i)) for i in range(5)]
    shots += [(24.4, None)]
    folder = anchors["apps"]+68
    # (arrival time, x, y, show a click). Coordinates are in the finished film.
    path = [(0, 727, 560, 0), (.6, 727, 560, 0), (1.4, folder, 686, 1),
            (3.1, 415, 150, 1), (4.6, 1060, 199, 1), (5.45, 490, 97, 0),
            (6.2, 418, 229, 1), (7.4, 423, 167, 1), (8.2, 820, 232, 0),
            (8.9, 838, 176, 1), (10.4, 1018, 310, 1), (11.6, 1138, 94, 1),
            (13.4, 455, 253, 1), (14.6, 496, 49, 1), (15.09, 549, 120, 1),
            (16.52, 1104, 180, 0), (17.2, 373, 48, 1), (18.28, 986, 256, 0),
            (19.27, anchors["apps"]+26, 686, 1), (20.1, 655, 419, 0),
            (21.6, 881, 322, 1), (22.73, 885, 91, 1), (23.94, 1000, 45, 0),
            (24.4, 1000, 45, 1), (24.94, 727, 560, 0), (25, 727, 560, 0)]
    return shots, path


def mouse(im, t, path):
    for (a, x0, y0, _), (b, x, y, _) in zip(path, path[1:]):
        if t < b:
            length = math.hypot(x-x0, y-y0)
            u = ease(1-(b-t)/min(b-a, .32+length*.00065))
            bend = math.sin(math.pi*u)*.065
            px, py = round(x0+(x-x0)*u-(y-y0)*bend), round(y0+(y-y0)*u+(x-x0)*bend)
            break
    for hit, cx, cy, click in path:
        if click and 0 <= t-hit < .34:
            u = (t-hit)/.34
            r = 6+18*ease(u)
            color = (126, 212, 255, round(205*(1-u)))
            ImageDraw.Draw(im, "RGBA").ellipse((cx-r, cy-r, cx+r, cy+r), outline=color, width=2)
    im.paste(cursor, (px-2, py-1), cursor)


def frames():
    shots, path = timeline()
    for i in range(DURATION*FPS):
        t = i/FPS
        idx = max(j for j, (time, _) in enumerate(shots) if time <= t)
        at, name = shots[idx]
        prev = shots[idx-1][1] if idx else None
        progress = ease((t-at)*4.5)
        if name and not prev and progress < 1:
            im = scene(name, progress).copy()
        elif prev and not name and progress < 1:
            im = scene(prev, 1-progress).copy()
        else:
            im = scene(name).copy()
        mouse(im, t, path)
        yield im


def export():
    # A loading placeholder has no graph or code in the body of the view.
    graphs = ("history", "filter", "marked", "target")
    for name in (*graphs, "unified", "split", "file"):
        body = panel(name)[0].crop((530, 220 if name in graphs else 130, 1070, 550))
        if sum(body.convert("L").histogram()[140:]) < 100:
            raise ValueError(f"{name} is still loading or empty. Recapture before exporting.")
    # Feed lossless frames to both encoders. Avoid GIF noise on stationary surfaces.
    raw = ["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
           "-s", "1280x720", "-r", str(FPS), "-i", "-", "-an"]
    source = OUT / "tour.mkv"
    with sp.Popen(raw + ["-c:v", "ffv1", "-threads", "4", str(source)], stdin=sp.PIPE) as pipe:
        for frame in frames():
            pipe.stdin.write(frame.tobytes())
        pipe.stdin.close()
        if pipe.wait():
            raise RuntimeError("frame encoding failed")
    encode = ["ffmpeg", "-v", "error", "-y", "-i", source, "-an"]
    sp.run([*encode, "-c:v", "libx264", "-threads", "4", "-pix_fmt", "yuv420p",
            "-crf", "14", "-movflags", "+faststart", MP4], check=True)
    colors = OUT / "palette.png"
    # The close button appears for just a few frames. Reserve its red so the global
    # palette doesn't replace it with the orange used for uncommitted changes.
    sp.run([*encode, "-vf", "palettegen=max_colors=255:reserve_transparent=1", "-frames:v", "1", colors], check=True)
    palette = Image.open(colors).convert("RGBA")
    with Image.open(LAYERS / "close4.png") as disc:
        palette.putpixel((14, 15), disc.convert("RGBA").getpixel((disc.width//4, disc.height//2)))
    palette.save(colors)
    loop = OUT / "shellite-demo.gif"
    sp.run([*encode, "-i", colors, "-lavfi", "paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle",
            "-loop", "0", "-final_delay", "7", loop], check=True)
    if loop.stat().st_size >= 10_000_000:
        raise ValueError(f"{loop} exceeds the 10 MB limit")
    with Image.open(loop) as film:
        if film.info.get("loop") != 0 or film.n_frames != FPS*DURATION or film.size != SIZE:
            raise ValueError("unexpected GIF format or frame count")
        first = film.convert("RGB")
        film.seek(film.n_frames-1)
        if ImageChops.difference(first, film.convert("RGB")).getbbox():
            raise ValueError("first and last frames must match")
    GIF.write_bytes(loop.read_bytes())
    source.unlink()
    print(GIF, GIF.stat().st_size, MP4, MP4.stat().st_size)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reuse", action="store_true", help="reuse the last private capture and UI layers")
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    if not args.reuse:
        capture()
    SHOTS = OUT / TAKE.read_text(encoding="utf-8") / "target/repo-check"
    layers = json.loads((LAYERS / "layers.json").read_text(encoding="utf-8"))
    anchors = {}
    base = desktop()
    cursor = pointer()
    export()
