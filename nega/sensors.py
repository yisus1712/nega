"""¿Hay alguna app usando el micrófono o la cámara ahora mismo? (registro de privacidad de Windows)"""
import os
import winreg
import psutil

BASE = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore"


def _running_names():
    out = set()
    try:
        # solo el nombre: pedir "exe" abre un handle por proceso y no se usa
        for p in psutil.process_iter(["name"]):
            n = (p.info.get("name") or "").lower()
            if n:
                out.add(n)
                out.add(n.replace(".exe", ""))
    except Exception:
        pass
    return out


def _label_from_sub(sub, is_nonpkg):
    if is_nonpkg:
        return os.path.basename(sub.replace("#", "\\"))
    return sub.split("_")[0]


def _in_use(cap, running, ignore_tokens):
    apps = []
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, BASE + "\\" + cap) as root:
            def check(key, name, is_nonpkg):
                try:
                    stop, _ = winreg.QueryValueEx(key, "LastUsedTimeStop")
                    start, _ = winreg.QueryValueEx(key, "LastUsedTimeStart")
                    if stop == 0 and start:
                        low = name.lower()
                        if is_nonpkg and running:
                            bn = low.replace(".exe", "")
                            if low not in running and bn not in running:
                                return
                        if any(tok in low for tok in ignore_tokens):
                            return
                        if name not in apps:
                            apps.append(name)
                except OSError:
                    pass

            def walk(key, depth):
                i = 0
                while True:
                    try:
                        sub = winreg.EnumKey(key, i)
                    except OSError:
                        break
                    i += 1
                    try:
                        with winreg.OpenKey(key, sub) as k:
                            if sub == "NonPackaged" and depth == 0:
                                walk(k, 1)
                            else:
                                is_nonpkg = (depth == 1)
                                check(k, _label_from_sub(sub, is_nonpkg), is_nonpkg)
                    except OSError:
                        continue

            walk(root, 0)
    except OSError:
        return apps
    return apps


def state(ignore_csv=""):
    running = _running_names()
    ign = {"nega", "nega.exe", "electron.exe"} | {x.strip().lower() for x in str(ignore_csv or "").split(",") if x.strip()}
    return {"mic": _in_use("microphone", running, ign), "cam": _in_use("webcam", running, ign)}
