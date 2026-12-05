"""Responder a un WhatsApp desde la isla.

WhatsApp de escritorio no deja a otras apps usar la respuesta rápida de su notificación, así que
Nega hace lo mismo que harías tú: abre WhatsApp, busca el chat por su nombre, comprueba que el chat
abierto es exactamente ese y solo entonces pega el texto y lo envía. Si algo no cuadra, no envía nada.
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import subprocess
import time

_AUMID_FALLBACK = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"
UIA_EDIT, UIA_TEXT = 50004, 50020


def _wa_window():
    from . import taskbar
    for w in taskbar.windows(None):
        if "whatsapp" in (w.get("exe") or "").lower():
            return w["hwnd"]
    return None


def _norm(s: str) -> str:
    return " ".join(str(s or "").replace("‎", "").replace("‪", "").replace("‬", "").split()).casefold()


def _key(s: str) -> str:
    """Solo letras y números: así «Arabia 💗» y «Arabia ❤️» o con selectores de variante comparan igual."""
    return " ".join("".join(ch if ch.isalnum() else " " for ch in _norm(s)).split())


def _search_text(chat: str) -> str:
    """Lo que se escribe en el buscador de WhatsApp: el nombre sin emojis (los emojis rompen la búsqueda)."""
    return _key(chat) or chat


def _name_matches(name: str, chat: str) -> bool:
    nm, want = _norm(name), _norm(chat)
    if nm and (nm == want or nm.startswith(want + " ") or nm.startswith(want + ",")):
        return True
    kn, kw = _key(name), _key(chat)
    return bool(kw) and (kn == kw or kn.startswith(kw + " "))


def _edits(uia, U, root):
    cond = uia.CreatePropertyCondition(U.UIA_ControlTypePropertyId, UIA_EDIT)
    arr = root.FindAll(U.TreeScope_Descendants, cond)
    out = []
    for i in range(arr.Length if arr else 0):
        e = arr.GetElement(i)
        try:
            r = e.CurrentBoundingRectangle
            if r.right - r.left < 40:
                continue
            out.append((e, (r.left, r.top, r.right, r.bottom)))
        except Exception:
            continue
    return out


def _chat_header_is(uia, U, root, win_rc, chat: str, compose_rc) -> bool:
    """El nombre del chat debe aparecer como texto en la cabecera del panel derecho (encima del cuadro de escribir)."""
    want = _key(chat)
    try:
        cond = uia.CreatePropertyConditionEx(U.UIA_NamePropertyId, _search_text(chat).split(" ")[0], 2 | 1)
    except Exception:
        cond = uia.CreatePropertyCondition(U.UIA_ControlTypePropertyId, UIA_TEXT)
    arr = root.FindAll(U.TreeScope_Descendants, cond)
    top_limit = win_rc[1] + 150
    for i in range(arr.Length if arr else 0):
        e = arr.GetElement(i)
        try:
            if _key(e.CurrentName) != want:
                continue
            r = e.CurrentBoundingRectangle
            # cabecera del chat: arriba del todo y en la misma columna que el cuadro de escribir
            if r.top <= top_limit and r.left >= compose_rc[0] - 80:
                return True
        except Exception:
            continue
    return False


def _find_result(uia, U, root, win_rc, chat: str):
    """Resultado de búsqueda (panel izquierdo) que empieza por el nombre exacto del chat."""
    try:
        # solo elementos cuyo nombre contiene el del chat (búsqueda por subcadena, rápida aunque WhatsApp tenga miles de nodos)
        cond = uia.CreatePropertyConditionEx(U.UIA_NamePropertyId, _search_text(chat).split(" ")[0], 2 | 1)
    except Exception:
        cond = uia.CreateTrueCondition()
    arr = root.FindAll(U.TreeScope_Descendants, cond)
    best = None
    split_x = win_rc[0] + (win_rc[2] - win_rc[0]) * 0.45
    for i in range(arr.Length if arr else 0):
        e = arr.GetElement(i)
        try:
            if e.CurrentControlType == UIA_EDIT:
                continue
            if not _name_matches(e.CurrentName, chat):
                continue
            r = e.CurrentBoundingRectangle
            w, h = r.right - r.left, r.bottom - r.top
            if r.left > split_x or w < 120 or h < 30 or h > 120 or r.top < win_rc[1] + 90:
                continue
            if best is None or r.top < best[0][1]:
                best = ((r.left, r.top, r.right, r.bottom), e)
        except Exception:
            continue
    return best


# ---------- WhatsApp "fantasma": se usa sin que se vea ni aparezca delante ----------
u32 = ctypes.windll.user32
GWL_EXSTYLE, WS_EX_LAYERED, LWA_ALPHA = -20, 0x80000, 0x2
SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWMINNOACTIVE = 0, 4, 7


def _wa_main_hwnd() -> int | None:
    """Ventana principal de WhatsApp aunque esté minimizada u oculta en la bandeja."""
    import psutil
    pids = {p.pid for p in psutil.process_iter(["name"]) if "whatsapp" in (p.info["name"] or "").lower()}
    found = []

    def cb(h, _):
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value in pids:
            c = ctypes.create_unicode_buffer(128)
            u32.GetClassNameW(h, c, 128)
            n = u32.GetWindowTextLengthW(h)
            b = ctypes.create_unicode_buffer(n + 1)
            u32.GetWindowTextW(h, b, n + 1)
            if c.value == "WinUIDesktopWin32WindowClass" and "whatsapp" in b.value.lower():
                found.append(int(h))
        return True
    u32.EnumWindows(ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)(cb), 0)
    return found[0] if found else None


def _ghost_on(hwnd: int) -> dict:
    h = wt.HWND(hwnd)
    st = {"vis": bool(u32.IsWindowVisible(h)), "min": bool(u32.IsIconic(h)),
          "ex": u32.GetWindowLongW(h, GWL_EXSTYLE), "fg": int(u32.GetForegroundWindow() or 0)}
    u32.SetWindowLongW(h, GWL_EXSTYLE, st["ex"] | WS_EX_LAYERED)
    u32.SetLayeredWindowAttributes(h, 0, 1, LWA_ALPHA)  # 1/255: invisible, pero sigue pintando y recibiendo teclado
    if st["min"] or not st["vis"]:
        u32.ShowWindow(h, SW_SHOWNOACTIVATE)
    return st


def _ghost_off(hwnd: int, st: dict) -> None:
    from . import taskbar
    h = wt.HWND(hwnd)
    try:
        if not st["vis"]:
            u32.ShowWindow(h, SW_HIDE)
        elif st["min"]:
            u32.ShowWindow(h, SW_SHOWMINNOACTIVE)
        time.sleep(0.05)
        u32.SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA)
        u32.SetWindowLongW(h, GWL_EXSTYLE, st["ex"])
    finally:
        if st.get("fg") and st["fg"] != hwnd:
            try:
                taskbar.focus(st["fg"], toggle=False)
            except Exception:
                pass


def _open_result(U, el, rc) -> None:
    """Abre el resultado sin ratón (patrones UIA); si no se puede, clic real con la ventana encima un instante."""
    for pid, iface, meth in ((10000, "IUIAutomationInvokePattern", "Invoke"),
                             (10010, "IUIAutomationSelectionItemPattern", "Select"),
                             (10018, "IUIAutomationLegacyIAccessiblePattern", "DoDefaultAction")):
        try:
            pat = el.GetCurrentPattern(pid)
            if pat:
                getattr(pat.QueryInterface(getattr(U, iface)), meth)()
                return
        except Exception:
            continue
    from . import winput
    pt = wt.POINT()
    u32.GetCursorPos(ctypes.byref(pt))
    winput.move_to((rc[0] + rc[2]) // 2, (rc[1] + rc[3]) // 2)
    winput.click("left")
    winput.move_to(pt.x, pt.y)


def reply(chat: str, text: str, aumid: str = "", dry_run: bool = False) -> dict:
    """Responde sin que WhatsApp se vea: se hace invisible, se usa de fondo y se deja como estaba."""
    from . import clip, taskbar, tray_native, winput
    chat = str(chat or "").strip()
    text = str(text or "").strip()
    if not chat or (not text and not dry_run):
        return {"ok": False, "error": "Falta el chat o el texto"}
    hwnd = _wa_main_hwnd()
    if not hwnd:
        # WhatsApp cerrado del todo: hay que abrirlo (solo esta vez se verá un momento)
        subprocess.Popen(["explorer.exe", f"shell:AppsFolder\\{aumid or _AUMID_FALLBACK}"],
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        for _ in range(40):
            time.sleep(0.25)
            hwnd = _wa_main_hwnd()
            if hwnd and u32.IsWindowVisible(wt.HWND(hwnd)):
                time.sleep(1.5)
                break
    if not hwnd:
        return {"ok": False, "error": "No se pudo abrir WhatsApp"}
    old_clip = None
    try:
        old_clip = clip.get_text()
    except Exception:
        pass
    st = _ghost_on(hwnd)
    try:
        taskbar.focus(hwnd, toggle=False)
        time.sleep(0.5)
        uia, U = tray_native._get_uia()
        root = uia.ElementFromHandle(wt.HWND(hwnd))
        rc = wt.RECT()
        u32.GetWindowRect(wt.HWND(hwnd), ctypes.byref(rc))
        win_rc = (rc.left, rc.top, rc.right, rc.bottom)

        # 1) buscador de chats: el primer campo de texto del panel izquierdo
        eds = _edits(uia, U, root)
        left = [x for x in eds if x[1][0] < win_rc[0] + (win_rc[2] - win_rc[0]) * 0.45 and x[1][1] < win_rc[1] + 220]
        if not left:
            return {"ok": False, "error": "No encuentro el buscador de WhatsApp"}
        search = sorted(left, key=lambda x: x[1][1])[0][0]
        search.SetFocus()
        time.sleep(0.12)
        winput.combo("ctrl+a")
        clip.set_text(_search_text(chat))
        winput.combo("ctrl+v")
        time.sleep(1.0)
        # 2) abrir el resultado cuyo nombre es el del chat
        hit = None
        for _ in range(4):  # los resultados de búsqueda tardan un poco en aparecer
            hit = _find_result(uia, U, root, win_rc, chat)
            if hit:
                break
            time.sleep(0.5)
        if not hit:
            winput.combo("esc")
            return {"ok": False, "error": f"No encuentro el chat «{chat}» en WhatsApp"}
        if dry_run:
            winput.combo("esc")
            return {"ok": True, "dry": True}
        _open_result(U, hit[1], hit[0])
        time.sleep(0.9)
        # 3) cuadro de escribir del chat (panel derecho, abajo)
        eds = _edits(uia, U, root)
        right = [x for x in eds if x[1][0] > win_rc[0] + (win_rc[2] - win_rc[0]) * 0.3 and x[1][1] > win_rc[1] + (win_rc[3] - win_rc[1]) * 0.6]
        if not right:
            return {"ok": False, "error": "No se abrió el chat"}
        compose, compose_rc = sorted(right, key=lambda x: -x[1][1])[0]
        # 4) comprobación: el chat abierto es exactamente el del aviso
        if not _chat_header_is(uia, U, root, win_rc, chat, compose_rc):
            return {"ok": False, "error": f"No he podido confirmar que el chat abierto sea «{chat}»; no he enviado nada"}
        compose.SetFocus()
        time.sleep(0.1)
        clip.set_text(text)
        winput.combo("ctrl+v")
        time.sleep(0.25)
        winput.combo("enter")
        time.sleep(0.35)
        return {"ok": True}
    except Exception as exc:
        return {"ok": False, "error": f"Error al responder: {exc}"}
    finally:
        try:
            _ghost_off(hwnd, st)
        except Exception:
            pass
        if old_clip is not None:
            try:
                clip.set_text(old_clip)
            except Exception:
                pass
