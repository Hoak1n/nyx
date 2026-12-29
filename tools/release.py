"""Подготовить выпуск Nyx для GitHub: python tools/release.py "🖥 Заголовок. Пояснение ⇒ 🖥 Title. Explanation" …
Берёт target/dist/nyxd.exe (cargo build --profile dist) и ../check/new/Nyx.apk (app/scripts/build-apk.sh), кладёт в release/ шесть файлов:
Nyx-Setup.exe, latest.json, latest.json.sig — для ПК, Nyx.apk, phone.json, phone.json.sig — для телефона. К выпуску прикладывают все шесть.
Их прикладывают к выпуску с меткой v<версия>. Закрытый ключ — в %USERPROFILE%\\.nyx-release\\update.key, в проект он не попадает."""
import base64, glob, hashlib, json, os, re, subprocess, sys, zipfile
from nacl.signing import SigningKey, VerifyKey

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTEXT = b"nyx-update-1\n"
PHONE = b"nyx-phone-1\n"
APK = os.path.join(ROOT, "..", "check", "new", "Nyx.apk")
CERT = "d76901c8673177a2ccd6296b644249d7945468ae4bdb14650db06f3f24b74878"  # sha256 сертификата подписи: с другим обновление не встанет поверх


def make(exe, version, notes, out, key):
    data = open(exe, "rb").read()
    assert data[:2] == b"MZ", "это не exe"
    os.makedirs(out, exist_ok=True)
    m = {"version": version, "file": "Nyx-Setup.exe", "size": len(data), "sha256": hashlib.sha256(data).hexdigest(), "notes": notes}
    raw = json.dumps(m, ensure_ascii=False, indent=1).encode()
    for name, b in (("Nyx-Setup.exe", data), ("latest.json", raw), ("latest.json.sig", base64.b64encode(key.sign(CONTEXT + raw).signature))):
        open(os.path.join(out, name), "wb").write(b)



def phone(tag, notes, out, key):
    """Приложение: проверить, что это настоящая сборка, и подписать список для телефонов."""
    want = json.load(open(os.path.join(ROOT, "app", "app.json"), encoding="utf-8"))["expo"]
    version, code = want["version"], want["android"]["versionCode"]
    a, b, c = map(int, version.split("."))
    assert code == a * 10000 + b * 100 + c, "versionCode в app.json должен быть из версии: 1.2.3 → 10203, иначе Android не поставит поверх"
    tools = sorted(glob.glob("E:/Android/sdk/build-tools/*"))[-1]
    info = subprocess.run([f"{tools}/aapt2.exe", "dump", "badging", APK], capture_output=True, encoding="utf-8", check=True).stdout
    assert f"versionCode='{code}' versionName='{version}'" in info, "apk собран не из этой версии"
    env = {**os.environ, "JAVA_HOME": "E:/Android/jdk17"}
    cert = subprocess.run(["E:/Android/jdk17/bin/java.exe", "-jar", f"{tools}/lib/apksigner.jar", "verify", "--print-certs", APK], capture_output=True, encoding="utf-8", errors="replace", check=True, env=env).stdout
    assert CERT in cert, "apk подписан чужим ключом"
    js = zipfile.ZipFile(APK).read("assets/index.android.bundle")
    assert b"https://github.com/Hoak1n/nyx/releases" in js and b"127.0.0.1:8798" not in js, "это сборка для проверок, выпускать её нельзя"
    data = open(APK, "rb").read()
    raw = json.dumps({"version": version, "tag": tag, "file": "Nyx.apk", "size": len(data), "sha256": hashlib.sha256(data).hexdigest(), "notes": notes},
                     ensure_ascii=False, indent=1).encode()
    for name, x in (("Nyx.apk", data), ("phone.json", raw), ("phone.json.sig", base64.b64encode(key.sign(PHONE + raw).signature))):
        open(os.path.join(out, name), "wb").write(x)


def check(line):
    """Строка «что нового» — на двух языках, в каждом значок, короткий заголовок и пояснение: так её разбирают окно и телефон."""
    assert line.count(" ⇒ ") == 1 and len(line) <= 400, f"нужны два языка, русский ⇒ English, до 400 знаков: {line}"
    for s in line.split(" ⇒ "):
        icon, _, body = s.partition(" ")
        title, dot, text = body.partition(". ")
        assert icon and not any(c.isalnum() for c in icon) and dot and text and len(title) <= 40, f"нужно «значок Заголовок до 40 знаков. Пояснение»: {s}"


if __name__ == "__main__":
    if not sys.argv[1:]:
        sys.exit(__doc__)
    assert len(sys.argv) <= 13, "пунктов не больше 12"
    for n in sys.argv[1:]:
        check(n)
    key = SigningKey(base64.b64decode(open(os.path.expanduser("~/.nyx-release/update.key")).read()))
    pub = base64.b64decode(open(os.path.join(ROOT, "res", "update.pub")).read())
    assert bytes(key.verify_key) == pub, "ключ не от этого Nyx: обновления с ним не примет ни один ПК"
    version = re.search(r'^version = "([\d.]+)"', open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8").read(), re.M)[1]
    exe = os.path.join(ROOT, "target", "dist", "nyxd.exe")
    data = open(exe, "rb").read()
    assert f"nyx-version={version};".encode() in data, "exe собран не из этой версии"
    assert b"NYX_UPDATE_KEY" not in data, "это сборка для проверок (update_test), выпускать её нельзя"
    assert b"github.com/" in data and b"Hoak1n/nyx" in data, "в exe нет адреса обновлений: собери заново"
    out = os.path.join(ROOT, "release")
    os.makedirs(out, exist_ok=True)
    phone(f"v{version}", sys.argv[1:], out, key)   # сначала телефон: у него проверок больше, и до них ничего не пишем
    make(exe, version, sys.argv[1:], out, key)
    print("Готово:", version)
