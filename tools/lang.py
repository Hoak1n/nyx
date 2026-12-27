"""Словарь русский → английский. python tools/lang.py: собирает lang/en.json (окно, сервер) и en.json приложения, проверяет, что переведено всё.
Строка словаря: русский ⇒ английский; {0}, {1} — значения. Русский текст остаётся прямо в коде: T('Найдено: {0}', n)."""
import glob, html, json, os, re, sys
from html.parser import HTMLParser

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.environ.get("NYX_APP", r"E:\python\pult\app")
CYR = re.compile("[А-Яа-яЁё]")


def load(name):
    d = {}
    for n, line in enumerate(open(f"{ROOT}/lang/{name}.txt", encoding="utf-8").read().split("\n"), 1):
        if not line:
            continue
        a, sep, b = line.partition(" ⇒ ")
        assert sep and b, f"{name}.txt:{n}: {line}"
        a, b = (x.replace("\\n", "\n").replace("\\\\", "\\") for x in (a, b))
        assert not CYR.search(b), f"{name}.txt:{n}: в переводе остался русский"
        assert set(re.findall(r"\{\w+\}", a)) == set(re.findall(r"\{\w+\}", b)), f"{name}.txt:{n}: разные значения"
        assert d.get(a, b) == b, f"{name}.txt:{n}: переведено по-разному: {a}"
        d[a] = b
    return d


def js_keys(text):
    out = set()
    for m in re.finditer(r"\bT\(\s*'((?:\\.|[^'\\])*)'", text):
        out.add(re.sub(r"\\(.)", lambda x: "\n" if x[1] == "n" else x[1], m[1]))
    return out


def html_keys(text):
    out = set()

    class P(HTMLParser):
        skip = 0

        def handle_starttag(s, t, a):
            s.skip += t in ("script", "style")
            out.update(v.strip() for k, v in a if v and k in ("title", "aria-label", "placeholder", "alt") and CYR.search(v))

        def handle_endtag(s, t):
            s.skip -= t in ("script", "style")

        def handle_data(s, d):
            if not s.skip and CYR.search(d):
                out.add(d.strip())

    P().feed(text)
    return out


def main():
    phone, server, window = load("phone"), load("server"), load("window")
    clash = [k for k in phone if k in window and phone[k] != window[k]]
    bad = 0
    dump = lambda p, d: open(p, "w", encoding="utf-8", newline="\n").write(json.dumps(d, ensure_ascii=False, separators=(",", ":"), sort_keys=True))
    ui = "".join(open(f"{ROOT}/ui/{f}.html", encoding="utf-8").read() for f in ("index", "setup"))
    want = js_keys(ui) | html_keys(open(f"{ROOT}/ui/index.html", encoding="utf-8").read()) | html_keys(open(f"{ROOT}/ui/setup.html", encoding="utf-8").read())
    full = server | {k: v for k, v in phone.items() if k in server or k in want} | window
    only_ru = {"На трусики", "Ещё котика", "Котик", "Русский"}  # секретный раздел есть только в русском Nyx
    for k in sorted(want - full.keys() - only_ru):
        bad += 1
        print("окно, нет перевода:", repr(k))
    dump(f"{ROOT}/lang/en.json", full)
    if os.path.isdir(APP):
        app = set()
        for f in [f"{APP}/App.js", *(f for f in glob.glob(f"{APP}/src/*.js") if not f.endswith("lang.js"))]:
            app |= js_keys(open(f, encoding="utf-8").read())
        for k in sorted(k for k in app if CYR.search(k) and k not in phone and k not in server):
            bad += 1
            print("телефон, нет перевода:", repr(k))
        dump(f"{APP}/src/en.json", server | phone)
    print(f"фраз: телефон {len(phone)}, сервер {len(server)}, окно {len(window)}; без перевода {bad}; разный перевод в окне и телефоне: {clash}")
    return bad


if __name__ == "__main__":
    sys.exit(bool(main()))
