"""Подготовить выпуск Nyx для GitHub: python tools/release.py "Что нового ⇒ What is new" …
Берёт target/dist/nyxd.exe (cargo build --profile dist), кладёт в release/ три файла: Nyx-Setup.exe, latest.json, latest.json.sig.
Их прикладывают к выпуску с меткой v<версия>. Закрытый ключ — в %USERPROFILE%\\.nyx-release\\update.key, в проект он не попадает."""
import base64, hashlib, json, os, re, sys
from nacl.signing import SigningKey, VerifyKey

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTEXT = b"nyx-update-1\n"


def make(exe, version, notes, out, key):
    data = open(exe, "rb").read()
    assert data[:2] == b"MZ", "это не exe"
    os.makedirs(out, exist_ok=True)
    m = {"version": version, "file": "Nyx-Setup.exe", "size": len(data), "sha256": hashlib.sha256(data).hexdigest(), "notes": notes}
    raw = json.dumps(m, ensure_ascii=False, indent=1).encode()
    for name, b in (("Nyx-Setup.exe", data), ("latest.json", raw), ("latest.json.sig", base64.b64encode(key.sign(CONTEXT + raw).signature))):
        open(os.path.join(out, name), "wb").write(b)


if __name__ == "__main__":
    if not sys.argv[1:]:
        sys.exit(__doc__)
    assert all(" ⇒ " in n and len(n) <= 400 for n in sys.argv[1:]), "каждая строка — на двух языках: русский ⇒ English"
    key = SigningKey(base64.b64decode(open(os.path.expanduser("~/.nyx-release/update.key")).read()))
    pub = base64.b64decode(open(os.path.join(ROOT, "res", "update.pub")).read())
    assert bytes(key.verify_key) == pub, "ключ не от этого Nyx: обновления с ним не примет ни один ПК"
    version = re.search(r'^version = "([\d.]+)"', open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8").read(), re.M)[1]
    exe = os.path.join(ROOT, "target", "dist", "nyxd.exe")
    data = open(exe, "rb").read()
    assert f"nyx-version={version};".encode() in data, "exe собран не из этой версии"
    assert b"NYX_UPDATE_KEY" not in data, "это сборка для проверок (update_test), выпускать её нельзя"
    make(exe, version, sys.argv[1:], os.path.join(ROOT, "release"), key)
    print("Готово:", version)
