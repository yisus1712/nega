"""Avisos de Windows (WhatsApp, Discord, correo…) leídos con permiso del sistema, solo en memoria."""
import ctypes
import ctypes.wintypes as wt
import hashlib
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
        # «Borrar todo»: lo que Windows tenga de antes de este momento ya no se vuelve a enseñar.
        # También se guardan huellas (sin texto) para los avisos de Windows que no exponen
        # creation_time: al llegar uno nuevo, los antiguos no reaparecen con otro id.
        self.cleared_at = 0.0
        self.cleared_keys = set()
        self.on_clear = None
        self._en_privado = False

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
        if _is_private_mode():
            # Bloqueado, presentando o jugando a pantalla completa: se leen al terminar. Antes se
            # daban por vistos y esos avisos no salían nunca en la lista (ni los de antes de abrir Nega).
            self._en_privado = True
            return
        callados = self._en_privado   # llegaron entretanto: a la lista, sin saltar de golpe en la isla
        self._en_privado = False
        fresh = []
        for n in ns:
            nid = n.id
            if nid in self.seen:
                continue
            self.seen.add(nid)
            if len(self.seen) > 2000:
                self.seen = set(list(self.seen)[-1000:])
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
            has_creation_time = False
            try:
                ct = getattr(n, "creation_time", None)
                if ct is not None:
                    ts = ct.timestamp()
                    has_creation_time = True
            except Exception:
                pass
            title = texts[0] if texts else app
            body = " · ".join(texts[1:])[:300]
            signature = _signature(app, title, body)
            if ts <= self.cleared_at or (self.cleared_at and not has_creation_time and signature in self.cleared_keys):
                continue
            item = {"id": nid, "app": app, "aumid": aumid, "icon": key if _icons.get(key) else None,
                    "title": title, "body": body, "time": ts}
            fresh.append(item)
        was_first = self.first
        self.first = False
        if fresh:
            fresh.sort(key=lambda it: it["time"])
            self.items = (fresh[::-1] + self.items)[:40]
            if not was_first and not callados:   # lo que ya estaba al abrir Nega se lista, pero no salta en la isla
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
        # Antes también se olvidaba qué avisos se habían visto y, en la siguiente lectura,
        # todos los que seguían en Windows volvían a aparecer (y a saltar en la isla).
        for it in self.items:
            self.cleared_keys.add(_signature(it.get("app", ""), it.get("title", ""), it.get("body", "")))
        self.items = []
        self.cleared_at = time.time()
        if self.on_clear:
            try:
                self.on_clear(self.cleared_at, self.cleared_keys)
            except Exception:
                pass


def _signature(app, title, body):
    raw = f"{app}\x1f{title}\x1f{body}".encode("utf-8", "replace")
    return hashlib.sha1(raw).hexdigest()


def icon(key):
    return _icons.get(key)
