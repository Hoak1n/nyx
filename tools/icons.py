"""Значки nyx.ico и tray.ico из котика в ui/index.html. Рисует Edge без окна.
python tools/icons.py [папка для просмотра]"""
import base64, io, json, os, re, shutil, subprocess, sys, tempfile, time, urllib.request

import websockets.sync.client as wsc
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
src = open(os.path.join(ROOT, "ui", "index.html"), encoding="utf-8").read()
svg = re.search(r'<svg id="eye".*?</svg>', src, re.S)[0]
js = "const Eye = " + src.split("const Eye = ")[1].split("\n// ---------- ночь")[0]


def page(plate, line, whiskers, eyes):
    """plate — тёмная плитка под котиком; eyes — насколько открыты глаза (в мелком значке крупнее)."""
    size = "width:760px;height:760px;margin:132px" if plate else "width:1000px;height:1000px;margin:12px"
    bg = '<div style="position:absolute;inset:24px;border-radius:230px;background:linear-gradient(150deg,#3A1670,#160A2C 60%,#2A0D3E)"></div>' if plate else ""
    code = js.replace("  return {\n    blink", f"  Object.assign(to,{{o:{eyes}}});kick();\n  return {{\n    blink")
    return (f"<body style='margin:0;overflow:hidden;background:transparent'>{bg}<div style='position:absolute'><style>#eye{{{size};overflow:visible}}"
            f"#e-head{{stroke-width:{line}}}{'' if whiskers else '#e-wh{display:none}'}</style>{svg}</div>"
            f"<script>const $=(i)=>document.getElementById(i),calm=true,Night={{asleep:false}};{code}</script>")


def render(pages):
    t = tempfile.mkdtemp(prefix="nyxicon-")
    ed = subprocess.Popen([EDGE, "--headless=new", "--remote-debugging-port=18797", f"--user-data-dir={t}/e", "--no-first-run", "about:blank"],
                          stdout=-3, stderr=-3, creationflags=0x08000000)
    try:
        for _ in range(60):
            try:
                url = next(x for x in json.load(urllib.request.urlopen("http://127.0.0.1:18797/json")) if x["type"] == "page")["webSocketDebuggerUrl"]
                break
            except Exception:
                time.sleep(.2)
        out = []
        with wsc.connect(url, max_size=None) as ws:
            def cmd(i, m, **p):
                ws.send(json.dumps({"id": i, "method": m, "params": p}))
                while (r := json.loads(ws.recv())).get("id") != i:
                    pass
                return r["result"]
            cmd(1, "Emulation.setDeviceMetricsOverride", width=1024, height=1024, deviceScaleFactor=1, mobile=False)
            cmd(2, "Emulation.setDefaultBackgroundColorOverride", color={"r": 0, "g": 0, "b": 0, "a": 0})
            for h in pages:
                f = os.path.join(t, "p.html")
                open(f, "w", encoding="utf-8").write("<!DOCTYPE html><meta charset=utf-8>" + h)
                cmd(3, "Page.navigate", url="file:///" + f.replace("\\", "/"))
                time.sleep(.8)
                out.append(Image.open(io.BytesIO(base64.b64decode(cmd(4, "Page.captureScreenshot", format="png")["data"]))).convert("RGBA"))
        return out
    finally:
        ed.kill()
        ed.wait()
        time.sleep(.5)
        shutil.rmtree(t, ignore_errors=True)


big, mid, tiny = render([page(True, 26, True, 1), page(False, 44, False, 1.1), page(False, 62, False, 1.3)])
fit = lambda im, n: im.resize((n, n), Image.LANCZOS)


def ico(name, frames):
    frames[-1].save(os.path.join(ROOT, "res", name), sizes=[f.size for f in frames], append_images=frames[:-1])


pick = lambda n: big if n >= 64 else mid if n >= 40 else tiny
ico("nyx.ico", [fit(pick(n), n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
ico("tray.ico", [fit(tiny if n < 40 else mid, n) for n in (16, 20, 24, 32, 40, 48, 64)])
if len(sys.argv) > 1:
    o = Image.new("RGB", (900, 560), "#202028")
    o.paste("#e8e8ee", (450, 0, 900, 560))
    for x0 in (0, 450):
        x = x0 + 10
        for n in (16, 20, 24, 32, 48, 64, 128):
            o.paste(fit(pick(n), n), (x, 20), fit(pick(n), n))
            x += n + 12
        o.paste(fit(big, 256), (x0 + 10, 170), fit(big, 256))
        z = fit(tiny, 16).resize((128, 128), Image.NEAREST)
        o.paste(z, (x0 + 290, 170), z)
    o.save(os.path.join(sys.argv[1], "icons.png"))
