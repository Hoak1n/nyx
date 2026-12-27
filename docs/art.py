"""Картинки для страницы GitHub: python docs/art.py (нужны Microsoft Edge и pillow). Рисует docs/*.png из векторов в стиле окна Nyx."""
import os, random, subprocess, sys, tempfile
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
FONTS = "".join(f"@font-face{{font-family:Nunito;font-weight:{w};src:url(file:///{HERE}/../ui/fonts/Nunito_{n}.ttf)}}".replace("\\", "/")
                for w, n in ((600, "600SemiBold"), (800, "800ExtraBold"), (900, "900Black")))
DEFS = '''<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#2A1257"/><stop offset=".55" stop-color="#150A2C"/><stop offset="1" stop-color="#3A1238"/></linearGradient>
<linearGradient id="sky" x2="0" y2="1"><stop stop-color="#2E1466"/><stop offset="1" stop-color="#9B4FD6"/></linearGradient><linearGradient id="mn" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#fff"/><stop offset="1" stop-color="#D3B4FF"/></linearGradient>
<linearGradient id="ac" x1="0" x2="1"><stop stop-color="#9333EA"/><stop offset="1" stop-color="#E879F9"/></linearGradient><linearGradient id="ar" x2="0" y2="1"><stop stop-color="#E879F9" stop-opacity=".45"/><stop offset="1" stop-color="#E879F9" stop-opacity="0"/></linearGradient>
<symbol id="sc" viewBox="0 0 320 200" preserveAspectRatio="xMidYMid slice"><rect width="320" height="200" fill="url(#sky)"/><path d="M206 36A30 30 0 1 0 234 77A26 26 0 0 1 206 36Z" fill="url(#mn)"/>
<path d="M0 142L46 100L82 130L136 78L190 134L232 104L320 158V200H0Z" fill="#341766"/><path d="M0 170Q70 134 150 164T320 156V200H0Z" fill="#1D0C40"/>
<g fill="#fff"><circle cx="60" cy="40" r="1.4"/><circle cx="110" cy="26" r="1"/><circle cx="146" cy="50" r="1.300"/><circle cx="264" cy="32" r="1.300"/><circle cx="288" cy="74" r="1"/><circle cx="28" cy="72" r="1"/></g></symbol></defs>'''
CUR = '<path d="M0 0L0 22L5.500 17L9 25L12.500 23.500L9 15.500L16.500 15.500Z" fill="#fff" stroke="#1D0C40" stroke-width="1.500" stroke-linejoin="round"/>'


def stars(w, h, n, seed, hole=None):
    r = random.Random(seed)
    p = [(r.randint(0, w), r.randint(0, h), r.choice([.8, 1, 1.3, 1.9]), r.uniform(.25, .9)) for _ in range(n)]
    return "".join(f'<circle cx="{x}" cy="{y}" r="{s}" fill="#fff" opacity="{o:.2f}"/>' for x, y, s, o in p
                   if not (hole and hole[0] < x < hole[2] and hole[1] < y < hole[3]))


def laptop(x, y, w):
    h = w * .62
    return (f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{w*.035}" fill="#0B0618" stroke="#7D55C7" stroke-width="2"/><svg x="{x+w*.028}" y="{y+w*.028}" width="{w*.944}" height="{h-w*.056}"><use href="#sc" width="{w*.944}" height="{h-w*.056}"/></svg>'
            f'<path d="M{x-w*.1} {y+h}H{x+w*1.1}L{x+w*1.145} {y+h+w*.045}Q{x+w*1.15} {y+h+w*.062} {x+w*1.125} {y+h+w*.062}H{x-w*.125}Q{x-w*.15} {y+h+w*.062} {x-w*.145} {y+h+w*.045}Z" fill="#2B1A4F" stroke="#7D55C7" stroke-width="2" stroke-linejoin="round"/>')


def phone(x, y, w, h, inner, turn=0):
    return f'<g transform="rotate({turn} {x+w/2} {y+h/2})"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{w*.17}" fill="#160C2C" stroke="#C79BFF" stroke-width="2.500"/><g transform="translate({x} {y})">{inner}</g></g>'


# котик из окна Nyx (формы посчитаны функцией shape из ui/index.html), выглядывает из-за ноутбука
CAT = {"head": "M270.0 120.0L546 516Q625 498 704 516L989.1 127.4C1043.8 334.1 1043.8 491.9 976 678Q988 712 1030 715C975 880 750 965 625 1136C500 965 275 880 220 715Q262 712 274 678C205.0 490.0 205.0 330.0 270.0 120.0z",
       "in1": "M282.0 183.0Q345.0 370.0 425 547Q360 575 312 645C240 520 235.0 330.0 282.0 183.0z",
       "in2": "M274.6 189.5Q342.1 372.2 425 547Q360 575 312 645C240 520 233.3 334.1 274.6 189.5z",
       "eye": "M311.1 733.0C431.2 722.4 555.4 780.2 570.6 891.0C449.0 886.3 347.8 883.8 311.1 733.0z"}


def cat(x, y, h, look):
    m = 'transform="matrix(-1 0 0 1 1250 0)"'
    return (f'<defs><linearGradient id="ce" gradientUnits="userSpaceOnUse" x1="0" y1="180" x2="0" y2="645"><stop offset=".1" stop-color="#7A05C9"/><stop offset=".6" stop-color="#C026F5"/><stop offset="1" stop-color="#FF4DF5"/></linearGradient>'
            f'<linearGradient id="ci" gradientUnits="userSpaceOnUse" x1="0" y1="735" x2="0" y2="885"><stop stop-color="#7A0BD6"/><stop offset=".5" stop-color="#D935FB"/><stop offset="1" stop-color="#FF8CFA"/></linearGradient>'
            f'<clipPath id="cc"><path d="{CAT["eye"]}"/><path d="{CAT["eye"]}" {m}/></clipPath></defs>'
            f'<g transform="translate({x} {y}) scale({h/1070}) translate(-200 -90)"><path d="{CAT["head"]}" fill="#14051F" stroke="#F6B8FF" stroke-width="17" stroke-linejoin="round"/>'
            f'<path d="{CAT["in1"]}" fill="url(#ce)"/><path d="{CAT["in2"]}" fill="url(#ce)" {m}/><g fill="url(#ci)"><path d="{CAT["eye"]}"/><path d="{CAT["eye"]}" {m}/></g>'
            f'<g clip-path="url(#cc)" transform="translate({look[0]} {look[1]})"><g fill="#0B0212"><ellipse cx="462" cy="812" rx="22" ry="54"/><ellipse cx="788" cy="812" rx="22" ry="54"/></g><g fill="#fff"><circle cx="478" cy="780" r="12"/><circle cx="804" cy="780" r="12"/></g></g></g>')


def paw(x, y):
    return f'<g transform="translate({x} {y})" stroke="#F6B8FF" stroke-width="2.600" stroke-linecap="round"><path d="M0 2Q0 -13 18 -13T36 2V10Q36 21 27 21Q22 21 21.500 17Q18 24 14.500 17Q14 21 9 21Q0 21 0 10Z" fill="#14051F" stroke-linejoin="round"/><path d="M14.500 17V10M21.500 17V10"/></g>'


def banner(sub, note):
    ui = '''<svg x="18" y="38" width="114" height="72"><use href="#sc" width="114" height="72"/></svg><rect x="18" y="38" width="114" height="72" rx="4" stroke="#7D55C7" fill="none"/>
<g fill="#2B1A4F"><rect x="18" y="122" width="53" height="42" rx="12"/><rect x="79" y="122" width="53" height="42" rx="12"/><rect x="18" y="172" width="53" height="42" rx="12"/><rect x="18" y="224" width="114" height="34" rx="12"/></g><rect x="79" y="172" width="53" height="42" rx="12" fill="#A855F7"/>
<g stroke="#D9C6FF" stroke-width="2.200" fill="none" stroke-linecap="round" stroke-linejoin="round"><rect x="37.500" y="142" width="14" height="10" rx="2"/><path d="M40.500 142v-3a4 4 0 0 1 8 0v3M111 147a8 8 0 1 1-8-11a6 6 0 0 0 8 11zM36 188h6l2 3h9v11h-17z"/><path stroke="#fff" d="M105.500 185v8M100 188a8 8 0 1 0 11 0"/></g><path d="M26 246l12-7 10 4 14-10 12 6 14-4 16 5" stroke="#E879F9" stroke-width="2.500" fill="none" stroke-linecap="round" stroke-linejoin="round"/>'''
    return 1280, 440, 0, f'''<rect width="1280" height="440" fill="url(#bg)"/>{stars(1280, 330, 90, 7, (60, 95, 640, 325))}<path d="M0 392Q200 330 430 380T860 372T1280 350V440H0Z" fill="#0D061D"/>
<text x="76" y="212" font-weight="900" font-size="132" fill="#F4EEFF" letter-spacing="-3">Nyx</text><text x="82" y="264" font-weight="800" font-size="29" fill="#D9C6FF">{sub}</text><text x="82" y="302" font-weight="600" font-size="21" fill="#A892CF">{note}</text>
{cat(752, 14, 196, (34, 12))}{laptop(660, 168, 372)}{paw(716, 166)}{paw(908, 166)}<g transform="translate(828 296)">{CUR}</g>{phone(1050, 122, 150, 284, ui, 5)}'''


def scene(seed, body):
    return 840, 520, 44, f'<rect width="840" height="520" fill="url(#bg)"/>{stars(840, 400, 46, seed)}<path d="M0 462Q150 420 330 452T620 446T840 428V520H0Z" fill="#0D061D"/>{body}'


def f_screen():
    # телефон лежит горизонтально: на нём тот же экран и палец ведёт ту же стрелку
    p = '<svg x="16" y="14" width="348" height="172"><use href="#sc" width="348" height="172"/></svg><g transform="translate(196 92)">' + CUR + '</g><circle cx="200" cy="96" r="30" fill="#F0ABFC" fill-opacity=".22" stroke="#F0ABFC" stroke-width="2.500"/>'
    big = f'<g transform="translate(396 196) scale(1.4)">{CUR}</g>'
    return scene(3, laptop(196, 48, 448) + big + f'<g transform="rotate(-4 600 390)"><rect x="410" y="290" width="380" height="200" rx="32" fill="#0B0618" stroke="#C79BFF" stroke-width="3"/><g transform="translate(410 290)">{p}</g></g>')


def card(x, y, turn, kind, k=1):
    art = {"pic": '<rect x="14" y="14" width="92" height="66" rx="8" fill="url(#sky)"/><path d="M14 72L42 46L62 64L80 50L106 74V80H14Z" fill="#341766"/><circle cx="82" cy="32" r="8" fill="#fff"/>',
           "music": '<path d="M46 74V34L82 26V66" stroke="#F0ABFC" stroke-width="6" fill="none" stroke-linejoin="round"/><circle cx="38" cy="74" r="9" fill="#F0ABFC"/><circle cx="74" cy="66" r="9" fill="#F0ABFC"/>',
           "doc": '<g stroke="#C79BFF" stroke-width="6" stroke-linecap="round"><path d="M24 28H96M24 46H96M24 64H72"/></g>'}[kind]
    return f'<g transform="translate({x} {y}) rotate({turn}) scale({k})"><rect width="120" height="112" rx="20" fill="#241448" stroke="#7D55C7" stroke-width="2.500"/>{art}<rect x="14" y="90" width="58" height="8" rx="4" fill="#5B3A96"/></g>'


def f_files():
    rows = "".join(f'<rect x="20" y="{96+i*62}" width="170" height="50" rx="16" fill="#2B1A4F"/><rect x="32" y="{108+i*62}" width="26" height="26" rx="8" fill="{c}"/><rect x="70" y="{112+i*62}" width="{w}" height="7" rx="3.500" fill="#D9C6FF"/><rect x="70" y="{126+i*62}" width="{w*.55}" height="6" rx="3" fill="#6E4BA8"/>' for i, (c, w) in enumerate((("#A855F7", 92), ("#E879F9", 70), ("#7C3AED", 100), ("#A855F7", 60))))
    find = '<rect x="20" y="34" width="170" height="46" rx="23" fill="#3B2470" stroke="#C79BFF" stroke-width="2"/><circle cx="46" cy="56" r="8" stroke="#fff" stroke-width="3" fill="none"/><path d="M52 62l7 7" stroke="#fff" stroke-width="3" stroke-linecap="round"/><rect x="72" y="53" width="64" height="8" rx="4" fill="#C79BFF"/>'
    trail = '<path d="M250 372C330 440 440 430 520 340" stroke="url(#ac)" stroke-width="4" stroke-dasharray="2 14" stroke-linecap="round" fill="none"/>'
    return scene(11, laptop(70, 120, 340) + trail + card(286, 60, -10, "pic", 1.15) + card(404, 196, 7, "music", 1.05) + card(300, 300, -4, "doc", .95) + phone(560, 54, 210, 400, find + rows, 4))


def f_apps():
    def row(i, c, w, hot=False):
        y = 62 + i * 70
        end = f'<circle cx="418" cy="{y+27}" r="16" fill="#E8517C"/><path d="M412 {y+21}l12 12M424 {y+21}l-12 12" stroke="#fff" stroke-width="3" stroke-linecap="round"/>' if hot else ''
        return f'<rect x="24" y="{y}" width="420" height="54" rx="18" fill="{"#3A1A4E" if hot else "#24153F"}"/><rect x="36" y="{y+10}" width="34" height="34" rx="11" fill="{c}"/><rect x="86" y="{y+15}" width="{90+i*17%50}" height="8" rx="4" fill="#D9C6FF"/><rect x="86" y="{y+33}" width="290" height="8" rx="4" fill="#120824"/><rect x="86" y="{y+33}" width="{w}" height="8" rx="4" fill="{"#F472B6" if hot else "url(#ac)"}"/>{end}'
    panel = f'<g transform="translate(46 60) rotate(-3 230 190)"><rect width="468" height="364" rx="30" fill="#160C2C" stroke="#7D55C7" stroke-width="2.500"/><circle cx="36" cy="34" r="7" fill="#E879F9"/><rect x="54" y="29" width="110" height="10" rx="5" fill="#8E6FC4"/>{row(0,"#A855F7",268,True)}{row(1,"#7C3AED",168)}{row(2,"#E879F9",96)}{row(3,"#6D28D9",44)}</g>'
    dial = '<g transform="translate(476 96)"><rect width="300" height="330" rx="30" fill="#1B0F38" stroke="#C79BFF" stroke-width="2.500"/><path d="M84 152A78 78 0 1 1 216 152" stroke="#120824" stroke-width="18" stroke-linecap="round" fill="none"/><path d="M84 152A78 78 0 0 1 190 42" stroke="url(#ac)" stroke-width="18" stroke-linecap="round" fill="none"/><text x="156" y="126" text-anchor="middle" font-weight="900" font-size="52" fill="#fff">62°</text><path d="M24 290V252L62 236L98 250L140 208L180 232L222 196L276 222V290Z" fill="url(#ar)"/><path d="M24 252L62 236L98 250L140 208L180 232L222 196L276 222" stroke="#E879F9" stroke-width="5" stroke-linejoin="round" stroke-linecap="round" fill="none"/></g>'
    return scene(5, panel + dial)


def f_power():
    ticks = "".join(f'<path d="M420 74V{94 if i % 3 else 102}" transform="rotate({i*30} 420 232)" stroke="#8E6FC4" stroke-width="{4 if i % 3 else 7}" stroke-linecap="round"/>' for i in range(12))
    ring = f'<circle cx="420" cy="232" r="184" fill="#160C2C" stroke="#4B2C86" stroke-width="3"/>{ticks}<circle cx="420" cy="232" r="184" fill="none" stroke="url(#ac)" stroke-width="12" stroke-linecap="round" stroke-dasharray="770 1156" transform="rotate(-90 420 232)"/><path d="M432 140A92 92 0 1 0 506 268A80 80 0 0 1 432 140Z" fill="url(#mn)"/>'
    zz = '<g font-weight="900" fill="#F0ABFC"><text x="478" y="196" font-size="44">z</text><text x="510" y="160" font-size="32">z</text></g>'
    def b(x, y, art): return f'<g transform="translate({x} {y})"><rect width="108" height="108" rx="32" fill="#2B1A4F" stroke="#7D55C7" stroke-width="2.500"/><g stroke="#fff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round" fill="none">{art}</g></g>'
    return scene(9, ring + zz + b(66, 176, '<rect x="34" y="50" width="40" height="30" rx="7"/><path d="M42 50V40a12 12 0 0 1 24 0v10"/>') + b(666, 176, '<path d="M54 28V54M36 38a26 26 0 1 0 36 0"/>'))


ART = {"banner": banner("Телефон как пульт для компьютера", "По домашнему Wi-Fi, без аккаунтов и облака"),
       "banner-en": banner("Your phone as a PC remote", "Over home Wi-Fi, no accounts, no cloud"),
       "screen": f_screen(), "files": f_files(), "apps": f_apps(), "power": f_power()}
BTN = {"windows": ("Скачать для Windows", "Windows 10 и 11"), "android": ("Скачать для Android", "установка из файла apk"),
       "windows-en": ("Get it for Windows", "Windows 10 and 11"), "android-en": ("Get it for Android", "installs from an apk file")}
ICON = {"windows": '<path d="M24 24l13-2v13H24zM39 21.700L56 19v16H39zM24 37h13v13l-13-2zM39 37h17v16l-17-2.700z" fill="#fff"/>',
        "android": '<path d="M23 45a17 17 0 0 1 34 0z" fill="#fff"/><path d="M29 31l-4-6M51 31l4-6" stroke="#fff" stroke-width="2.500" stroke-linecap="round"/><circle cx="33" cy="39" r="2" fill="#2B1A4F"/><circle cx="47" cy="39" r="2" fill="#2B1A4F"/>'}
for n, (t, s) in BTN.items():
    k = n.split("-")[0]
    c = ("#9333EA", "#A855F7") if k == "windows" else ("#2B1A4F", "#3B2470")
    ART[n] = 300, 72, 0, f'<defs><linearGradient id="g"><stop stop-color="{c[0]}"/><stop offset="1" stop-color="{c[1]}"/></linearGradient></defs><rect x="1" y="1" width="298" height="70" rx="22" fill="url(#g)" stroke="#A855F7" stroke-width="1.500"/>{ICON[k]}<g fill="#fff"><text x="74" y="33" font-size="18.500" font-weight="800">{t}</text><text x="74" y="53" font-size="13.500" font-weight="600" opacity=".85">{s}</text></g>'

with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
    for name in sys.argv[1:] or ART:
        w, h, r, body = ART[name]
        page = os.path.join(tmp, name + ".html")
        open(page, "w", encoding="utf-8").write(f'<meta charset="utf-8"><style>{FONTS}body{{margin:0;font-family:Nunito}}svg{{display:block}}body>svg{{border-radius:{r}px}}</style><svg width="{w}" height="{h}" viewBox="0 0 {w} {h}" fill="none" xmlns="http://www.w3.org/2000/svg">{DEFS}{body}</svg>')
        scale = 2 if w != 840 else 1
        subprocess.run([EDGE, "--headless=new", "--disable-gpu", f"--user-data-dir={tmp}/{name}", f"--window-size={max(w, 600)},{max(h, 300)}", f"--force-device-scale-factor={scale}",
                        "--default-background-color=00000000", "--hide-scrollbars", f"--screenshot={os.path.join(HERE, name + '.png')}", "file:///" + page.replace("\\", "/")],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=40)
        out = os.path.join(HERE, name + ".png")
        Image.open(out).crop((0, 0, w * scale, h * scale)).save(out, optimize=True)
