"""Лицензии чужих библиотек в Nyx → THIRD-PARTY.txt: python tools/licenses.py (нужны cargo и app/node_modules)."""
import glob, json, os, re, subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NAME = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense)", re.I)


def texts(d):
    out = []
    for f in sorted(os.listdir(d)):
        p = os.path.join(d, f)
        if NAME.match(f) and os.path.isfile(p) and os.path.getsize(p) < 200_000:
            out.append(open(p, encoding="utf-8", errors="replace").read().replace("\r\n", "\n").strip())
    return out


def crates(manifest, target):
    m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target,
                                            "--manifest-path", os.path.join(ROOT, manifest)]))
    for p in m["packages"]:
        if p["source"]:
            yield p["name"], p["version"], p["license"] or "see text", os.path.dirname(p["manifest_path"])


def node():
    lock = json.load(open(f"{ROOT}/app/package-lock.json", encoding="utf-8"))["packages"]
    for k, v in lock.items():
        d = f"{ROOT}/app/{k}"
        if k.startswith("node_modules/") and not v.get("dev") and os.path.isdir(d):
            yield k.split("node_modules/")[-1], v["version"], v.get("license") or "see text", d


if __name__ == "__main__":
    libs, by_text = {}, {}
    for name, ver, lic, d in [*crates("Cargo.toml", "x86_64-pc-windows-msvc"), *crates("unlock/Cargo.toml", "x86_64-pc-windows-msvc"),
                              *crates("app/modules/nyx-remote/rust/Cargo.toml", "aarch64-linux-android"), *node()]:
        libs[f"{name} {ver}"] = lic
        for t in texts(d):
            by_text.setdefault(t, set()).add(f"{name} {ver}")
    with open(f"{ROOT}/THIRD-PARTY.txt", "w", encoding="utf-8", newline="\n") as f:
        f.write("Nyx uses these open source libraries. Their license texts follow the list.\n\n")
        f.writelines(f"{k}: {v}\n" for k, v in sorted(libs.items()))
        for t, who in sorted(by_text.items(), key=lambda x: sorted(x[1])):
            f.write(f"\n{'=' * 80}\n{', '.join(sorted(who))}\n\n{t}\n")
    print(f"библиотек {len(libs)}, разных текстов {len(by_text)}, {os.path.getsize(f'{ROOT}/THIRD-PARTY.txt') // 1024} КБ")
