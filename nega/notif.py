"""Avisos de Windows (WhatsApp, Discord, correo…) leídos con permiso del sistema, solo en memoria."""
import ctypes
import ctypes.wintypes as wt
import time

try:
    from winrt.windows.ui.notifications.management import UserNotificationListener
    from winrt.windows.ui.notifications import NotificationKinds
    from winrt.windows.foundation import Size
    HAVE = True
except Exception:  # pragma: no cover
    HAVE = False

from . import media

_icons = {}      # clave de app -> bytes del icono
_sh32 = ctypes.windll.shell32
_u32 = ctypes.windll.user32


def _is_private_mode():
    try:
        h = _u32.OpenInputDesktop(0, False, 0x0001)
        if not h:
            return True
        _u32.CloseDesktop(h)
    except Exception:
        pass
    try:
        st = wt.DWORD()
        if _sh32.SHQueryUserNotificationState(ctypes.byref(st)) == 0:
            if int(st.value) in (2, 3, 4):  # QUNS_BUSY / D3D_FULL_SCREEN / PRESENTATION_MODE
                return True
    except Exception:
        pass
    return False


def _key(name):
    return "".join(ch for ch in (name or "app").lower() if ch.isalnum())[:40] or "app"


async def _logo(info):
    try:
        ref = info.display_info.get_logo(Size(64, 64))
        return await media._read_thumb(ref)
    except Exception:
        return None


class Watcher:
    def __init__(self, on_new):
        self.on_new = on_new
        self.items = []
        self.seen = set()
        self.ok = HAVE
        self.first = True
        self.listener = None
        self._denied_at = 0.0
        self._custom_seq = 0

    async def poll(self):
        if not HAVE:
            return
        if not self.ok:
            if time.time() - self._denied_at < 30.0:
                return
            self.ok = True
        try:
            if self.listener is None:
                self.listener = UserNotificationListener.current
                status = await self.listener.request_access_async()
                if int(status) != 1:   # 1 = permitido
                    self.ok = False
                    self._denied_at = time.time()
                    self.listener = None
                    return
            ns = await self.listener.get_notifications_async(NotificationKinds.TOAST)
        except Exception:
            self.listener = None
            return
        private = _is_private_mode()
        fresh = []
        for n in ns:
            nid = n.id
            if nid in self.seen:
                continue
            self.seen.add(nid)
            if len(self.seen) > 2000:
                self.seen = set(list(self.seen)[-1000:])
            if self.first or private:
                continue  # no anunciar ni guardar si bloqueado/presentación
            try:
                info = n.app_info
                app = (info.display_info.display_name or "").strip()
                aumid = getattr(info, "app_user_model_id", "") or ""
            except Exception:
                info, app, aumid = None, "Aviso", ""
            if not app:
                app = aumid.split("!")[0].split(".")[-1] or "Aviso"
            texts = []
            try:
                vis = n.notification.visual
                b = vis.get_binding("ToastGeneric")
                if not b:
                    bs = list(getattr(vis, "bindings", None) or [])
                    b = bs[0] if bs else None
                texts = [t.text.strip() for t in b.get_text_elements() if t.text and t.text.strip()] if b else []
            except Exception:
                pass
            key = _key(aumid or app)
            if info is not None and not _icons.get(key):
                lg = await _logo(info)
                if lg:
                    if len(_icons) > 128:
                        _icons.clear()
                    _icons[key] = lg
            ts = time.time()
            try:
                ct = getattr(n, "creation_time", None)
                if ct is not None:
                    ts = ct.timestamp()
            except Exception:
                pass
            item = {"id": nid, "app": app, "aumid": aumid, "icon": key if _icons.get(key) else None,
                    "title": texts[0] if texts else app, "body": " · ".join(texts[1:])[:300],
                    "time": ts}
            fresh.append(item)
        self.first = False
        if fresh:
            self.items = (fresh[::-1] + self.items)[:40]
            for it in fresh:
                await self.on_new(it)

    async def push_custom(self, app: str, title: str, body: str = "", *, test: bool = False):
        self._custom_seq += 1
        it = {
            "id": int(time.time() * 1000) * 1000 + (self._custom_seq % 1000),
            "app": app or "Nega",
            "aumid": "",
            "icon": None,
            "title": title or (app or "Nega"),
            "body": body[:300],
            "time": time.time(),
            "test": bool(test),
        }
        self.items = ([it] + self.items)[:40]
        await self.on_new(it)
        return it

    def clear(self):
        self.items = []
        self.seen.clear()


def icon(key):
    return _icons.get(key)
