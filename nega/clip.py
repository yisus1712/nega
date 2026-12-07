"""Portapapeles de Windows: texto, archivos e imágenes copiadas, con historial opcional."""
import base64
import ctypes
import ctypes.wintypes as wt
import io
import json
import os
import struct
import threading
import time

try:
    from PIL import Image
    HAVE_PIL = True
except Exception:
    HAVE_PIL = False

u32 = ctypes.WinDLL("user32", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
sh32 = ctypes.WinDLL("shell32", use_last_error=True)

u32.OpenClipboard.argtypes = (wt.HWND,)
u32.OpenClipboard.restype = wt.BOOL
u32.CloseClipboard.restype = wt.BOOL
u32.EmptyClipboard.restype = wt.BOOL
u32.GetClipboardData.argtypes = (wt.UINT,)
u32.GetClipboardData.restype = wt.HANDLE
u32.SetClipboardData.argtypes = (wt.UINT, wt.HANDLE)
u32.SetClipboardData.restype = wt.HANDLE
u32.IsClipboardFormatAvailable.argtypes = (wt.UINT,)
u32.IsClipboardFormatAvailable.restype = wt.BOOL
u32.GetClipboardSequenceNumber.restype = wt.DWORD
u32.RegisterClipboardFormatW.argtypes = (wt.LPCWSTR,)
u32.RegisterClipboardFormatW.restype = wt.UINT
k32.GlobalAlloc.argtypes = (wt.UINT, ctypes.c_size_t)
k32.GlobalAlloc.restype = wt.HGLOBAL
k32.GlobalLock.argtypes = (wt.HGLOBAL,)
k32.GlobalLock.restype = wt.LPVOID
k32.GlobalUnlock.argtypes = (wt.HGLOBAL,)
k32.GlobalSize.argtypes = (wt.HGLOBAL,)
k32.GlobalSize.restype = ctypes.c_size_t
k32.GlobalFree.argtypes = (wt.HGLOBAL,)
k32.GlobalFree.restype = wt.HGLOBAL
sh32.DragQueryFileW.argtypes = (wt.HANDLE, wt.UINT, wt.LPWSTR, wt.UINT)
sh32.DragQueryFileW.restype = wt.UINT

CF_DIB, CF_UNICODETEXT, CF_HDROP = 8, 13, 15
_MAX_TEXT_BYTES = 1_000_000
_UNSET = object()
_CLIP_LOCK = threading.Lock()
# Los gestores de contraseñas y navegadores en incógnito marcan así lo que copian: no lo guardamos.
_FMT_EXCL = u32.RegisterClipboardFormatW("ExcludeClipboardContentFromMonitorProcessing")
_FMT_VIEWER_IGN = u32.RegisterClipboardFormatW("Clipboard Viewer Ignore")
_FMT_HIST = u32.RegisterClipboardFormatW("CanIncludeInClipboardHistory")
_FMT_CLOUD = u32.RegisterClipboardFormatW("CanUploadToCloudClipboard")


def _dword_zero(fmt):
    if not fmt or not u32.IsClipboardFormatAvailable(fmt):
        return False
    h = u32.GetClipboardData(fmt)
    if not h:
        return False
    sz = k32.GlobalSize(h)
    if sz < 4:
        return False
    p = k32.GlobalLock(h)
    if not p:
        return False
    try:
        return struct.unpack("<I", ctypes.string_at(p, 4))[0] == 0
    finally:
        k32.GlobalUnlock(h)


def _is_sensitive_clipboard():
    if (_FMT_EXCL and u32.IsClipboardFormatAvailable(_FMT_EXCL)) or (_FMT_VIEWER_IGN and u32.IsClipboardFormatAvailable(_FMT_VIEWER_IGN)):
        return True
    if _dword_zero(_FMT_HIST) or _dword_zero(_FMT_CLOUD):
        return True
    return False


def _read_unicode_h(h):
    if not h:
        return None
    sz = k32.GlobalSize(h)
    if not sz or sz > _MAX_TEXT_BYTES:
        return None
    p = k32.GlobalLock(h)
    if not p:
        return None
    try:
        raw = ctypes.string_at(p, sz)
        s = raw.decode("utf-16-le", "ignore")
        nul = s.find("\x00")
        return s[:nul] if nul >= 0 else s
    finally:
        k32.GlobalUnlock(h)


def _open():
    for _ in range(20):
        if u32.OpenClipboard(None):
            return True
        time.sleep(0.02)
    return False


def get_text():
    with _CLIP_LOCK:
        if not _open():
            return None
        try:
            if not u32.IsClipboardFormatAvailable(CF_UNICODETEXT):
                return None
            return _read_unicode_h(u32.GetClipboardData(CF_UNICODETEXT))
        finally:
            u32.CloseClipboard()


def set_text(text):
    data = str(text).encode("utf-16-le") + b"\x00\x00"
    with _CLIP_LOCK:
        if not _open():
            return False
        h = None
        try:
            u32.EmptyClipboard()
            h = k32.GlobalAlloc(0x0002, len(data))
            if not h:
                return False
            p = k32.GlobalLock(h)
            if not p:
                k32.GlobalFree(h)
                return False
            ctypes.memmove(p, data, len(data))
            k32.GlobalUnlock(h)
            if not u32.SetClipboardData(CF_UNICODETEXT, h):
                k32.GlobalFree(h)
                return False
            return True
        finally:
            u32.CloseClipboard()


def _put(fmt, data):
    """Copia bytes a memoria global y los deja en el portapapeles (ya abierto) con ese formato."""
    h = k32.GlobalAlloc(0x0002, len(data))
    if not h:
        return False
    p = k32.GlobalLock(h)
    if not p:
        k32.GlobalFree(h)
        return False
    ctypes.memmove(p, data, len(data))
    k32.GlobalUnlock(h)
    if not u32.SetClipboardData(fmt, h):
        k32.GlobalFree(h)
        return False
    return True


def set_files(paths):
    """Copia archivos como lo hace el Explorador (Ctrl+C): se pegan en carpetas, WhatsApp, Discord..."""
    paths = [str(p) for p in paths if p]
    if not paths:
        return False
    # DROPFILES: pFiles=20, pt=(0,0), fNC=0, fWide=1, y la lista de rutas UTF-16 terminada en doble nulo
    data = struct.pack("<IiiII", 20, 0, 0, 0, 1) + ("\0".join(paths) + "\0\0").encode("utf-16-le")
    effect = struct.pack("<I", 1)  # DROPEFFECT_COPY
    with _CLIP_LOCK:
        if not _open():
            return False
        try:
            u32.EmptyClipboard()
            ok = _put(CF_HDROP, data)
            _put(u32.RegisterClipboardFormatW("Preferred DropEffect"), effect)
            return ok
        finally:
            u32.CloseClipboard()


def set_image_file(path):
    """Copia una imagen (png, jpg, webp...) para pegarla como imagen: CF_DIB para casi todo y
    «PNG» para las apps que lo prefieren (navegadores, Discord), que así conservan la transparencia."""
    if not HAVE_PIL:
        return False
    try:
        with Image.open(str(path)) as src:
            src.load()
            rgba = src.convert("RGBA")
        png = io.BytesIO()
        rgba.save(png, format="PNG")
        bmp = io.BytesIO()
        rgba.convert("RGB").save(bmp, format="BMP")
        dib = bmp.getvalue()[14:]
    except Exception:
        return False
    with _CLIP_LOCK:
        if not _open():
            return False
        try:
            u32.EmptyClipboard()
            ok = _put(CF_DIB, dib)
            _put(u32.RegisterClipboardFormatW("PNG"), png.getvalue())
            return ok
        finally:
            u32.CloseClipboard()


def set_image(png_bytes):
    """Pone una imagen PNG en el portapapeles de Windows como CF_DIB."""
    if not HAVE_PIL or not png_bytes or len(png_bytes) > 20 * 1024 * 1024:
        return False
    try:
        with Image.open(io.BytesIO(png_bytes)) as src:
            im = src.convert("RGBA")
            buf = io.BytesIO()
            im.save(buf, format="BMP")
            dib = buf.getvalue()[14:]  # quitar cabecera BITMAPFILEHEADER de 14 bytes
    except Exception:
        return False
    with _CLIP_LOCK:
        if not _open():
            return False
        try:
            u32.EmptyClipboard()
            h = k32.GlobalAlloc(0x0002, len(dib))
            if not h:
                return False
            p = k32.GlobalLock(h)
            if not p:
                k32.GlobalFree(h)
                return False
            ctypes.memmove(p, dib, len(dib))
            k32.GlobalUnlock(h)
            if not u32.SetClipboardData(CF_DIB, h):
                k32.GlobalFree(h)
                return False
            return True
        finally:
            u32.CloseClipboard()


def _read_dib(h):
    if not HAVE_PIL or not h:
        return None
    sz = k32.GlobalSize(h)
    if not sz or sz < 40 or sz > 48 * 1024 * 1024:
        return None
    p = k32.GlobalLock(h)
    if not p:
        return None
    try:
        raw = ctypes.string_at(p, sz)
    finally:
        k32.GlobalUnlock(h)
    try:
        hsz = struct.unpack("<I", raw[:4])[0]
        bpp = struct.unpack("<H", raw[14:16])[0]
        comp = struct.unpack("<I", raw[16:20])[0]
        clr = struct.unpack("<I", raw[32:36])[0]
        bitfields_extra = 12 if (comp == 3 and hsz == 40) else 0
        pal = (clr * 4) if clr else ((1 << bpp) * 4 if bpp <= 8 else bitfields_extra)
        hdr = struct.pack("<2sIHHI", b"BM", 14 + len(raw), 0, 0, 14 + hsz + pal)
        with Image.open(io.BytesIO(hdr + raw)) as src:
            w, ht = src.size
            if w <= 0 or ht <= 0:
                return None
            im = src.convert("RGBA")
            if max(w, ht) > 720:
                im.thumbnail((720, 720), Image.Resampling.LANCZOS)
            out = io.BytesIO()
            im.save(out, format="PNG", optimize=True)
            b = out.getvalue()
        return ("image", {"b64": base64.b64encode(b).decode("ascii"), "w": w, "h": ht, "bytes": len(b)})
    except Exception:
        return None


def _snapshot():
    """Devuelve (True, ('text'|'files'|'image', val) | None) si pudo abrir, o (False, None) si ocupado."""
    with _CLIP_LOCK:
        if not _open():
            return False, None
        try:
            if _is_sensitive_clipboard():
                return True, None
            if u32.IsClipboardFormatAvailable(CF_HDROP):
                h = u32.GetClipboardData(CF_HDROP)
                if h:
                    n = sh32.DragQueryFileW(h, 0xFFFFFFFF, None, 0)
                    paths = []
                    for i in range(min(n, 50)):
                        ln = sh32.DragQueryFileW(h, i, None, 0) + 1
                        buf = ctypes.create_unicode_buffer(ln)
                        sh32.DragQueryFileW(h, i, buf, ln)
                        if buf.value:
                            paths.append(buf.value)
                    return True, (("files", paths) if paths else None)
            if u32.IsClipboardFormatAvailable(CF_DIB):
                h = u32.GetClipboardData(CF_DIB)
                img = _read_dib(h)
                if img:
                    return True, img
            if u32.IsClipboardFormatAvailable(CF_UNICODETEXT):
                s = _read_unicode_h(u32.GetClipboardData(CF_UNICODETEXT))
                return True, (("text", s) if (s and s.strip()) else None)
        finally:
            u32.CloseClipboard()
    return True, None


class History:
    """Vigila el portapapeles (texto, archivos e imágenes), con persistencia y caducidad opcionales."""

    def __init__(self, limit=60, hours=0, persist_path=None):
        self.items = []
        self.limit = limit
        self.hours = hours
        self.persist_path = str(persist_path) if persist_path else None
        self.lock = threading.Lock()
        self._seq = None
        self._next_id = 1
        self._load()

    def configure(self, limit=None, hours=None, persist_path=_UNSET):
        with self.lock:
            if limit is not None:
                self.limit = max(5, min(200, int(limit)))
            if hours is not None:
                self.hours = max(0, int(hours))
            if persist_path is not _UNSET:
                self.persist_path = str(persist_path) if persist_path else None
            self._prune()
            self._save_locked()

    def _load(self):
        if not self.persist_path or not os.path.isfile(self.persist_path):
            return
        try:
            with open(self.persist_path, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, list):
                self.items = [i for i in data if isinstance(i, dict) and "id" in i and "type" in i]
                self._next_id = max((int(i["id"]) for i in self.items), default=0) + 1
                self._prune()
        except Exception:
            self.items = []

    def _save_locked(self):
        if not self.persist_path:
            return
        try:
            parent = os.path.dirname(self.persist_path)
            if parent:
                os.makedirs(parent, exist_ok=True)
            tmp = self.persist_path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(self.items, f, ensure_ascii=False)
            os.replace(tmp, self.persist_path)
        except Exception:
            pass

    def _prune(self):
        if self.hours > 0:
            cutoff = time.time() - self.hours * 3600
            self.items = [i for i in self.items if i.get("pinned") or i.get("time", 0) >= cutoff]
        self.items.sort(key=lambda i: (not i.get("pinned"), -i.get("time", 0)))
        pinned = [i for i in self.items if i.get("pinned")][:50]
        rest = [i for i in self.items if not i.get("pinned")][: self.limit]
        self.items = pinned + rest

    def start(self):
        threading.Thread(target=self._loop, daemon=True, name="clip").start()

    def _loop(self):
        while True:
            try:
                seq = u32.GetClipboardSequenceNumber()
                if seq != self._seq:
                    ok, snap = _snapshot()
                    if ok:
                        self._seq = seq
                        if snap:
                            self._add(*snap)
            except Exception:
                pass
            time.sleep(0.8)

    def _add(self, kind, value):
        with self.lock:
            was_pinned = False
            kept = []
            for i in self.items:
                dup = (i["type"] == "image" and i.get("value", {}).get("b64") == value.get("b64")) if kind == "image" else (i["type"] == kind and i["value"] == value)
                if dup:
                    was_pinned = was_pinned or bool(i.get("pinned"))
                else:
                    kept.append(i)
            self.items = kept
            self.items.insert(0, {"id": self._next_id, "type": kind, "value": value,
                                  "time": time.time(), "pinned": was_pinned})
            self._next_id += 1
            self._prune()
            self._save_locked()

    def list(self):
        with self.lock:
            self._prune()
            out = []
            for i in self.items:
                d = dict(i)
                if d.get("type") == "image" and isinstance(d.get("value"), dict):
                    d["value"] = {"w": d["value"].get("w", 0), "h": d["value"].get("h", 0), "hasImg": True}
                out.append(d)
            return out

    def get(self, item_id):
        with self.lock:
            for i in self.items:
                if i["id"] == item_id:
                    return dict(i)
        return None

    def image_bytes(self, item_id):
        it = self.get(item_id)
        if not it or it.get("type") != "image":
            return None
        b64 = (it.get("value") or {}).get("b64") or ""
        try:
            return base64.b64decode(b64)
        except Exception:
            return None

    def pin(self, item_id, pinned=True):
        with self.lock:
            for i in self.items:
                if i["id"] == item_id:
                    i["pinned"] = pinned
            self._prune()
            self._save_locked()

    def remove(self, item_id):
        with self.lock:
            self.items = [i for i in self.items if i["id"] != item_id]
            self._save_locked()

    def clear(self):
        with self.lock:
            self.items = [i for i in self.items if i.get("pinned")]
            self._save_locked()
