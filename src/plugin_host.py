"""Плагины Nyx: отдельный процесс Python, который запускает nyxd (plugins.rs).

Команды приходят строками JSON в stdin: {"n": номер, "op": "list|status|action|thumb", "a": [...]},
ответы — строками JSON в stdout: {"n", "r"} | {"n", "e": текст, "c": код}. stdin закрылся — выходим.
Что объявляет сам плагин (%APPDATA%\\Nyx\\plugins\\<имя>.py):
    INFO = {"id": "printer", "title": "Принтер", "icon": "box"}
    def status() -> dict; def action(name, args) -> dict; def thumb(key) -> bytes | None
"""
import base64
import importlib.util
import json
import os
import re
import sys
import threading
import time

FOLDER = sys.argv[1]
_out = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
os.dup2(2, 1)                      # print() внутри плагина не должен портить ответы
sys.stdout = sys.stderr
# команды читаем из своей копии stdin: программа, которую запустит плагин, иначе зависла бы на нашем канале
_in = os.fdopen(os.dup(0), "rb")
_nul = os.open(os.devnull, os.O_RDONLY)
os.dup2(_nul, 0)
os.close(_nul)
_out_lock = threading.Lock()
_lock = threading.Lock()
_mods, _seen, _scan_at = {}, {}, 0.0      # id → модуль; путь → время изменения
_ID = re.compile(r"[a-z0-9_]{1,30}")


def _scan():
    """Подхватить новые и изменённые файлы (не чаще раза в 3 с)."""
    global _scan_at
    if time.monotonic() - _scan_at < 3 and _scan_at:
        return
    _scan_at = time.monotonic()
    now = {}
    for n in os.listdir(FOLDER):
        if n.endswith(".py") and not n.startswith("_"):
            p = os.path.join(FOLDER, n)
            try:
                now[p] = os.path.getmtime(p)
            except OSError:
                pass
    for k, m in list(_mods.items()):
        if m.__file__ not in now:
            del _mods[k]
    for p in [p for p in _seen if p not in now]:
        del _seen[p]
    for p, mt in now.items():
        if _seen.get(p) == mt:
            continue
        _seen[p] = mt
        try:
            spec = importlib.util.spec_from_file_location("nyx_plugin_" + os.path.basename(p)[:-3], p)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            info = getattr(mod, "INFO", None)
            if not isinstance(info, dict) or not _ID.fullmatch(str(info.get("id", ""))) or not callable(getattr(mod, "status", None)):
                raise ValueError("нет INFO с id или функции status()")
            for k, m in list(_mods.items()):
                if m.__file__ == p:
                    del _mods[k]
            _mods[info["id"]] = mod
        except BaseException as e:             # кривой плагин не должен ронять остальные
            print(f"Nyx: плагин {os.path.basename(p)}: {type(e).__name__}: {e}", file=sys.stderr, flush=True)


def _all():
    with _lock:
        _scan()
        return list(_mods.items())


def _get(pid):
    mod = dict(_all()).get(pid) if isinstance(pid, str) else None
    if mod is None:
        raise KeyError("Нет такого плагина")
    return mod


def _status(mod):
    try:
        st = mod.status()
        return st if isinstance(st, dict) else {}
    except Exception as e:
        return {"subtitle": f"Плагин сломался: {type(e).__name__}", "state": "error"}


def op_list():
    out = []
    for pid, mod in _all():
        st = _status(mod)
        out.append({"id": pid, "title": str(mod.INFO.get("title") or pid)[:40], "icon": str(mod.INFO.get("icon") or "box")[:20],
                    "subtitle": str(st.get("subtitle") or "")[:120], "state": st.get("state") or "ok", "notify": st.get("notify")})
    return out


def op_status(pid):
    mod = _get(pid)
    return {**_status(mod), "title": str(mod.INFO.get("title") or pid)[:40]}


def op_action(pid, name, args):
    fn = getattr(_get(pid), "action", None)
    if not callable(fn) or not isinstance(name, str) or len(name) > 40:
        raise KeyError("Нет такого действия")
    r = fn(name, args if isinstance(args, dict) else {})
    return r if isinstance(r, dict) else {"ok": True}


def op_thumb(pid, key):
    fn = getattr(_get(pid), "thumb", None)
    data = fn(key) if callable(fn) and isinstance(key, str) and len(key) <= 100 else None
    if not data:
        raise KeyError("Нет картинки")
    return base64.b64encode(bytes(data)).decode()


OPS = {"list": op_list, "status": op_status, "action": op_action, "thumb": op_thumb}


def run(q):
    try:
        text = json.dumps({"n": q["n"], "r": OPS[q["op"]](*q["a"])}, ensure_ascii=False)
    except KeyError as e:
        text = json.dumps({"n": q["n"], "c": 404, "e": str(e.args[0]) if e.args else "Не найдено"})
    except Exception as e:
        text = json.dumps({"n": q["n"], "c": 500, "e": f"Плагин: {type(e).__name__}: {e}"[:200]})
    with _out_lock:
        _out.write(text + "\n")
        _out.flush()


for line in _in:
    threading.Thread(target=run, args=(json.loads(line),), daemon=True).start()
os._exit(0)
