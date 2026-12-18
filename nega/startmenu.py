"""Menú de Inicio de Nega: todas las apps del PC (escritorio y Store) con su icono, y abrirlas."""
import json
import os
import re
import subprocess
import threading
import time
from pathlib import Path

KNOWN = {
    "{6D809377-6AF0-444B-8957-A3773F02200E}": os.environ.get("ProgramW6432", r"C:\Program Files"),
    "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}": os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"),
    "{F38BF404-1D43-42F2-9305-67DE0B28FC23}": os.environ.get("WINDIR", r"C:\Windows"),
    "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}": os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "System32"),
    "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}": os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "SysWOW64"),
}
START_DIRS = [Path(os.environ.get("ProgramData", r"C:\ProgramData")) / "Microsoft" / "Windows" / "Start Menu" / "Programs",
              Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Windows" / "Start Menu" / "Programs"]
SKIP = re.compile(r"(uninstall|desinstalar|readme|léame|help|ayuda|documentation|website|web site|manual|release notes|faq)", re.I)

_cache = {"t": 0, "apps": [], "loading": False}
_cache_lock = threading.Lock()
_load_done = threading.Event()
_load_done.set()
CREATE_NO_WINDOW = 0x08000000


def _ps(cmd):
    full_cmd = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; " + cmd
    out = subprocess.run(["powershell", "-NoProfile", "-Command", full_cmd], capture_output=True, timeout=60,
                         creationflags=CREATE_NO_WINDOW)
    txt = out.stdout.decode("utf-8", "ignore").strip()
    if not txt:
        return []
    data = json.loads(txt)
    return data if isinstance(data, list) else [data]


def _lnk_index():
    idx = {}
    for d in START_DIRS:
        if d.exists():
            for p in d.rglob("*.lnk"):
                idx.setdefault(p.stem.lower(), str(p))
            # accesos .url (los juegos de Steam, Epic...): su IconFile trae el icono grande
            for p in d.rglob("*.url"):
                idx.setdefault(p.stem.lower(), str(p))
    return idx


def _uwp_logo(install, app_id):
    """Busca el logo pequeño de una app de la Store en su manifiesto."""
    try:
        man = (Path(install) / "AppxManifest.xml").read_text(encoding="utf-8", errors="ignore")
    except OSError:
        return ""
    app_part = man
    m = re.search(r'<Application[^>]*Id="%s"(.*?)</Application>' % re.escape(app_id), man, re.S)
    if m:
        app_part = m.group(1)
    lm = re.search(r'Square44x44Logo="([^"]+)"', app_part) or re.search(r'Square150x150Logo="([^"]+)"', app_part) \
        or re.search(r"<Logo>([^<]+)</Logo>", man)
    if not lm:
        return ""
    rel = Path(lm.group(1).replace("\\", "/"))
    folder = Path(install) / rel.parent
    stem, ext = rel.stem, rel.suffix or ".png"
    exact = folder / (stem + ext)
    cands = []
    try:
        for f in folder.glob(stem + "*" + ext):
            n = f.name.lower()
            score = 0
            if "targetsize-48" in n or "targetsize-64" in n:
                score = 5
            elif "targetsize" in n and "unplated" in n:
                score = 4
            elif "scale-200" in n:
                score = 3
            elif "scale-100" in n:
                score = 2
            if "contrast" in n:
                score -= 10
            cands.append((score, str(f)))
    except OSError:
        pass
    if exact.exists():
        cands.append((1, str(exact)))
    cands.sort(reverse=True)
    return cands[0][1] if cands else ""


_shell = {}


def _icon_cache_dir():
    from . import store
    d = store.APPDATA / "iconos-apps"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _shell_icon_file(app_id, size=64):
    """PNG del icono real de una app pedido al Shell por su AppID.

    Las apps de la Store y los juegos no siempre dan una ruta de imagen que se pueda leer
    (WindowsApps está protegida) y el menú acababa enseñando una letra. El Shell sí sabe
    pintar el icono de `shell:AppsFolder\\<AppID>`, así que se guarda una copia en datos\\."""
    if not app_id:
        return ""
    import hashlib
    dest = _icon_cache_dir() / (hashlib.sha1(app_id.encode("utf-8")).hexdigest()[:20] + ".png")
    try:
        if dest.is_file() and dest.stat().st_size > 0:
            return str(dest)
    except OSError:
        pass
    try:
        from . import taskbar
        data = taskbar._shell_image_png("shell:AppsFolder\\" + app_id, size)
    except Exception:
        data = None
    if not data:
        return ""
    data = _agrandar_si_enano(data, size)
    try:
        tmp = dest.with_suffix(".tmp")
        tmp.write_bytes(data)
        os.replace(tmp, dest)
    except OSError:
        return ""
    return str(dest)


def _ico_png(ico, size=64):
    """Pasa un .ico a PNG con su imagen más grande (los .ico de Steam traen hasta 256 px)."""
    import hashlib
    dest = _icon_cache_dir() / ("ico-" + hashlib.sha1(ico.lower().encode("utf-8")).hexdigest()[:20] + ".png")
    try:
        if dest.is_file() and dest.stat().st_size > 0 and dest.stat().st_mtime >= os.path.getmtime(ico):
            return str(dest)
        from PIL import Image
        im = Image.open(ico)
        tams = sorted(im.info.get("sizes") or [im.size], key=lambda t: t[0] * t[1])
        im.size = tams[-1]
        im = im.convert("RGBA")
        im.thumbnail((size, size), Image.LANCZOS)
        tmp = dest.with_suffix(".tmp")
        im.save(tmp, "PNG")
        os.replace(tmp, dest)
        return str(dest)
    except Exception:
        return ""


def _url_icon(url_file):
    """Icono de un acceso .url (IconFile=...), ya en PNG si es un .ico."""
    try:
        with open(url_file, encoding="utf-8", errors="ignore") as f:
            for linea in f:
                if linea.lower().startswith("iconfile="):
                    ruta = os.path.expandvars(linea.split("=", 1)[1].strip().strip('"'))
                    if ruta and os.path.isfile(ruta):
                        return _ico_png(ruta) if ruta.lower().endswith(".ico") else ruta
    except OSError:
        pass
    return ""


def _agrandar_si_enano(png_bytes, size):
    """El Shell, para apps cuyo icono solo trae 16 o 32 px, devuelve el dibujo pequeñito en
    medio de un lienzo de 64 (salía un puntito en el menú). Se recorta al dibujo y se escala."""
    try:
        import io
        from PIL import Image
        im = Image.open(io.BytesIO(png_bytes)).convert("RGBA")
        w, h = im.size
        # el marco tenue que a veces pinta el Shell (alfa bajo en el borde) no cuenta
        caja = im.getchannel("A").point(lambda v: 255 if v > 128 else 0).getbbox()
        if not caja:
            return png_bytes
        cw, ch = caja[2] - caja[0], caja[3] - caja[1]
        if max(cw, ch) >= w * 0.6:
            return png_bytes
        lado = max(cw, ch)
        cx, cy = (caja[0] + caja[2]) / 2, (caja[1] + caja[3]) / 2
        recorte = im.crop((int(cx - lado / 2), int(cy - lado / 2), int(cx - lado / 2) + lado, int(cy - lado / 2) + lado))
        grande = recorte.resize((int(size * 0.86),) * 2, Image.LANCZOS)
        lienzo = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        off = (size - grande.size[0]) // 2
        lienzo.alpha_composite(grande, (off, off))
        out = io.BytesIO()
        lienzo.save(out, "PNG")
        return out.getvalue()
    except Exception:
        return png_bytes


def _lnk_icon(lnk):
    """De un acceso directo saca el archivo que tiene el icono bueno (sin la flechita)."""
    if not lnk:
        return ""
    if lnk.lower().endswith(".url"):
        return _url_icon(lnk)
    try:
        if "sh" not in _shell:
            import comtypes
            import comtypes.client
            comtypes.CoInitialize()
            _shell["sh"] = comtypes.client.CreateObject("WScript.Shell", dynamic=True)
        sc = _shell["sh"].CreateShortcut(lnk)
        loc = (sc.IconLocation or "").split(",")[0].strip()
        if loc and os.path.exists(os.path.expandvars(loc)):
            return os.path.expandvars(loc)
        tgt = sc.TargetPath or ""
        if tgt and os.path.exists(tgt) and tgt.lower().endswith(".exe"):
            return tgt
    except Exception:
        pass
    return lnk


def _build():
    _shell.clear()  # el objeto COM es de cada hilo: uno nuevo en cada recarga
    apps = _ps("Get-StartApps | Select-Object Name,AppID | ConvertTo-Json -Compress")
    pkgs = {p["PackageFamilyName"]: p["InstallLocation"] for p in
            _ps("Get-AppxPackage | Select-Object PackageFamilyName,InstallLocation | ConvertTo-Json -Compress")
            if p.get("PackageFamilyName") and p.get("InstallLocation")}
    lnks = _lnk_index()
    out, seen = [], set()
    for a in apps:
        name, aid = (a.get("Name") or "").strip(), a.get("AppID") or ""
        if not name or not aid or SKIP.search(name) or name.lower() in seen:
            continue
        seen.add(name.lower())
        icon = ""
        if "!" in aid:
            # primero la imagen que pinta el Shell para el AppID (siempre se puede leer);
            # el logo del manifiesto queda como respaldo
            icon = _shell_icon_file(aid)
            if not icon:
                pfn, appid = aid.split("!", 1)
                if pfn in pkgs:
                    icon = _uwp_logo(pkgs[pfn], appid)
        else:
            m = re.match(r"(\{[0-9A-F-]+\})\\(.+)", aid, re.I)
            if m and m.group(1).upper() in KNOWN:
                p = os.path.join(KNOWN[m.group(1).upper()], m.group(2))
                if os.path.exists(p):
                    icon = p
            elif os.path.isabs(aid) and os.path.exists(aid):
                icon = aid
            if not icon:
                icon = _lnk_icon(lnks.get(name.lower(), ""))
                if icon and icon.lower().endswith(".url"):
                    icon = ""
            if not icon:
                # accesos sin ruta legible (juegos, apps instaladas por otra cuenta...)
                icon = _shell_icon_file(aid)
        if not icon and aid.lower() == "microsoft.windows.explorer":
            icon = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "explorer.exe")
        out.append({"name": name, "id": aid, "icon": icon, "store": "!" in aid})
    out.sort(key=lambda x: x["name"].lower())
    return out


def _disk_cache_path():
    from . import store
    return store.APPDATA / "start_apps_cache.json"


def _read_disk_cache():
    try:
        p = _disk_cache_path()
        if p.is_file():
            data = json.loads(p.read_text(encoding="utf-8"))
            if isinstance(data, dict) and isinstance(data.get("apps"), list):
                return (float(data.get("t", 0.0)) if data.get("v") == 2 else 0.0), data["apps"]
    except Exception:
        pass
    return 0.0, []


def _write_disk_cache(t, items):
    try:
        p = _disk_cache_path()
        p.parent.mkdir(parents=True, exist_ok=True)
        tmp = p.with_suffix(".tmp")
        tmp.write_text(json.dumps({"v": 2, "t": t, "apps": items}, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, p)
    except Exception:
        pass


def apps(force=False):
    """Lista de apps (carga caché instantánea en disco y refresca en segundo plano)."""
    need_wait = False
    with _cache_lock:
        if not force and not _cache["apps"]:
            dt, cached = _read_disk_cache()
            if cached:
                _cache["apps"] = cached
                _cache["t"] = dt
        expired = force or (time.time() - _cache["t"] > 600)
        if expired and not _cache["loading"]:
            _cache["loading"] = True
            _load_done.clear()

            def work():
                try:
                    res = _build()
                    now = time.time()
                    _write_disk_cache(now, res)
                    with _cache_lock:
                        _cache["apps"] = res
                        _cache["t"] = now
                finally:
                    with _cache_lock:
                        _cache["loading"] = False
                    _load_done.set()

            threading.Thread(target=work, daemon=True).start()
        need_wait = not _cache["apps"] and _cache["loading"]
    if need_wait:
        _load_done.wait(timeout=60)
    with _cache_lock:
        return list(_cache["apps"])


def launch(app_id):
    known = {a["id"] for a in _cache["apps"]}
    if app_id not in known:
        raise ValueError("App desconocida")
    subprocess.Popen(["explorer.exe", "shell:AppsFolder\\" + app_id], creationflags=CREATE_NO_WINDOW)
