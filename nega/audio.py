"""Volumen del PC, dispositivos de salida, mezclador por app y micrófono (Core Audio vía pycaw)."""
import concurrent.futures
import sys
import time
from pathlib import Path

try:
    if not hasattr(sys, "coinit_flags"):
        sys.coinit_flags = 0
    import comtypes
    from comtypes import CLSCTX_ALL
    from pycaw.pycaw import AudioUtilities, IAudioEndpointVolume
    HAVE_AUDIO = True
except Exception:  # pragma: no cover
    HAVE_AUDIO = False

E_RENDER, E_CAPTURE, ACTIVE = 0, 1, 1

# Core Audio es COM: todo pasa por un único hilo con COM iniciado.
_pool = concurrent.futures.ThreadPoolExecutor(
    max_workers=1, thread_name_prefix="audio",
    initializer=(lambda: comtypes.CoInitializeEx(0x0)) if HAVE_AUDIO else None)
_mic = {"muted": None, "since": None}


def _endpoint(dev):
    return dev.Activate(IAudioEndpointVolume._iid_, CLSCTX_ALL, None).QueryInterface(IAudioEndpointVolume)


def _speakers():
    return _endpoint(AudioUtilities.GetDeviceEnumerator().GetDefaultAudioEndpoint(E_RENDER, 1))


def _default_mic():
    return _endpoint(AudioUtilities.GetDeviceEnumerator().GetDefaultAudioEndpoint(E_CAPTURE, 1))


def _mics():
    col = AudioUtilities.GetDeviceEnumerator().EnumAudioEndpoints(E_CAPTURE, ACTIVE)
    out = []
    for i in range(col.GetCount()):
        try:
            out.append(_endpoint(col.Item(i)))
        except Exception:
            pass
    return out


def _get_state(hint_app="", hint_exe="", include_app=False):
    out = {}
    try:
        enum = AudioUtilities.GetDeviceEnumerator()
        def_dev = enum.GetDefaultAudioEndpoint(E_RENDER, 1)
        out["deviceName"] = AudioUtilities.CreateDevice(def_dev).FriendlyName
        sp = _endpoint(def_dev)
        out["volume"] = round(sp.GetMasterVolumeLevelScalar() * 100)
        out["muted"] = bool(sp.GetMute())
    except Exception:
        pass
    if include_app:
        try:
            sess = _match_media_session(_session_entries(), hint_app, hint_exe)
            if sess:
                out["appAudio"] = sess
        except Exception:
            pass
    try:
        dm = _default_mic()
        muted = bool(dm.GetMute())
        prev = _mic["muted"]
        if prev is not None and muted != prev:
            _mic["since"] = time.time()
        elif _mic["since"] is None:
            _mic["since"] = time.time()
        _mic["muted"] = muted
        out["micMuted"] = muted
        out["micSince"] = _mic["since"]
        out["hasMic"] = True
    except Exception:
        try:
            mics = _mics()
            muted = bool(mics) and all(m.GetMute() for m in mics)
            prev = _mic["muted"]
            if prev is not None and muted != prev:
                _mic["since"] = time.time()
            elif _mic["since"] is None:
                _mic["since"] = time.time()
            _mic["muted"] = muted
            out["micMuted"] = muted
            out["micSince"] = _mic["since"]
            out["hasMic"] = bool(mics)
        except Exception:
            pass
    return out


def _set_volume(pct):
    try:
        v = float(pct)
        sp = _speakers()
        sp.SetMasterVolumeLevelScalar(max(0.0, min(1.0, v / 100)), None)
        if v > 0 and sp.GetMute():
            sp.SetMute(0, None)
    except Exception:
        pass


def _toggle_mute():
    try:
        sp = _speakers()
        sp.SetMute(0 if sp.GetMute() else 1, None)
    except Exception:
        pass


def _set_mic(muted=None):
    mics = _mics()
    if not mics:
        return None
    if muted is None:
        try:
            muted = not bool(_default_mic().GetMute())
        except Exception:
            muted = not all(m.GetMute() for m in mics)
    for m in mics:
        try:
            m.SetMute(1 if muted else 0, None)
        except Exception:
            pass
    try:
        actual = bool(_default_mic().GetMute())
    except Exception:
        actual = bool(muted)
    _mic["muted"], _mic["since"] = actual, time.time()
    return actual


def _list_devices(flow=None):
    flow = E_RENDER if flow is None else flow
    enum = AudioUtilities.GetDeviceEnumerator()
    try:
        def_id = enum.GetDefaultAudioEndpoint(flow, 1).GetId()
    except Exception:
        def_id = ""
    col = enum.EnumAudioEndpoints(flow, ACTIVE)
    out = []
    for i in range(col.GetCount()):
        try:
            d = AudioUtilities.CreateDevice(col.Item(i))
            out.append({"id": d.id, "name": d.FriendlyName or "Salida de audio", "default": d.id == def_id})
        except Exception:
            pass
    return out


def _set_default_device(dev_id):
    try:
        AudioUtilities.SetDefaultDevice(str(dev_id))
        return True
    except Exception:
        return False


def _cycle_output():
    try:
        devs = _list_devices()
        if len(devs) < 2:
            return devs[0] if devs else None
        idx = next((i for i, d in enumerate(devs) if d["default"]), 0)
        nxt = devs[(idx + 1) % len(devs)]
        AudioUtilities.SetDefaultDevice(nxt["id"])
        return nxt
    except Exception:
        return None


def _proc_key(proc):
    try:
        exe = proc.exe()
        return Path(exe).name.lower() if exe else proc.name().lower()
    except Exception:
        try:
            return proc.name().lower()
        except Exception:
            return ""


def _session_entries():
    out = {}
    for s in AudioUtilities.GetAllSessions():
        try:
            if not s.Process or not s.SimpleAudioVolume:
                continue
            try:
                exe = s.Process.exe()
            except Exception:
                exe = ""
            bn = Path(exe).name.lower() if exe else s.Process.name().lower()
            if bn in ("audiodg.exe", "svchost.exe", "system", "idle"):
                continue
            sv = s.SimpleAudioVolume
            vol = round(sv.GetMasterVolume() * 100)
            muted = bool(sv.GetMute())
            active = getattr(s, "State", 0) == 1
            if bn not in out or (active and not out[bn].get("_active")):
                out[bn] = {
                    "pid": int(s.Process.pid),
                    "name": Path(exe).stem if exe else s.Process.name(),
                    "exe": exe or "",
                    "bn": bn,
                    "volume": vol,
                    "muted": muted,
                    "_active": active,
                }
        except Exception:
            continue
    return list(out.values())


def _match_media_session(entries, hint_app="", hint_exe=""):
    if not entries:
        return None
    hint_bn = Path(str(hint_exe or "")).name.lower() if hint_exe else ""
    raw_app = str(hint_app or "").split("!")[-1].replace(".exe", "").strip().lower()
    hint_tok = "".join(ch for ch in raw_app if ch.isalnum())
    best = None
    best_score = -1
    for it in entries:
        bn = (it.get("bn") or "").lower()
        nm = (it.get("name") or "").lower()
        nm_tok = "".join(ch for ch in nm if ch.isalnum())
        active = bool(it.get("_active"))
        score = 0
        if hint_bn and bn == hint_bn:
            score += 100
        elif hint_tok and len(hint_tok) >= 3 and (hint_tok in bn or (nm_tok and (hint_tok == nm_tok or hint_tok in nm_tok or nm_tok in hint_tok))):
            score += 65
        if active:
            score += 20
        if score > best_score and (score >= 65 or active):
            best_score = score
            best = it
    if not best:
        return None
    return {k: v for k, v in best.items() if k not in ("_active", "bn")}


def _list_sessions():
    res = []
    for v in _session_entries():
        res.append({k: val for k, val in v.items() if k not in ("_active", "bn")})
    return sorted(res, key=lambda x: x["name"].lower())


def _set_app_volume(pid, pct):
    pid = int(pid)
    v = float(pct)
    target_exe = None
    sessions = list(AudioUtilities.GetAllSessions())
    for s in sessions:
        if s.Process and s.Process.pid == pid:
            target_exe = _proc_key(s.Process)
            break
    val = max(0.0, min(1.0, v / 100))
    for s in sessions:
        try:
            if not s.Process or not s.SimpleAudioVolume:
                continue
            same = (s.Process.pid == pid)
            if not same and target_exe:
                same = _proc_key(s.Process) == target_exe
            if same:
                s.SimpleAudioVolume.SetMasterVolume(val, None)
                if v > 0 and s.SimpleAudioVolume.GetMute():
                    s.SimpleAudioVolume.SetMute(0, None)
        except Exception:
            continue


def _set_app_mute(pid, muted=None):
    pid = int(pid)
    target_exe = None
    cur_mute = False
    sessions = list(AudioUtilities.GetAllSessions())
    for s in sessions:
        if s.Process and s.Process.pid == pid:
            target_exe = _proc_key(s.Process)
            if s.SimpleAudioVolume:
                cur_mute = bool(s.SimpleAudioVolume.GetMute())
            break
    new_mute = (not cur_mute) if muted is None else bool(muted)
    for s in sessions:
        try:
            if not s.Process or not s.SimpleAudioVolume:
                continue
            same = (s.Process.pid == pid)
            if not same and target_exe:
                same = _proc_key(s.Process) == target_exe
            if same:
                s.SimpleAudioVolume.SetMute(1 if new_mute else 0, None)
        except Exception:
            continue
    return new_mute


_en_llamada = {}


def _apps_con_sesion(flujo):
    """Ejecutables (en minúsculas) con sonido abierto ahora mismo en ese sentido."""
    from pycaw.api.audiopolicy import IAudioSessionControl2, IAudioSessionManager2
    import psutil
    out = set()
    col = AudioUtilities.GetDeviceEnumerator().EnumAudioEndpoints(flujo, ACTIVE)
    for i in range(col.GetCount()):
        try:
            m = col.Item(i).Activate(IAudioSessionManager2._iid_, CLSCTX_ALL, None).QueryInterface(IAudioSessionManager2)
            e = m.GetSessionEnumerator()
            for j in range(e.GetCount()):
                c = e.GetSession(j).QueryInterface(IAudioSessionControl2)
                if c.GetState() == 1 and c.GetProcessId():
                    out.add(psutil.Process(c.GetProcessId()).name().lower())
        except Exception:
            continue
    return out


def _in_call(bn):
    """¿Esa app está en llamada? Empieza cuando abre el micrófono y dura mientras siga sonando algo:
    si al silenciarse suelta el micrófono, los botones no pueden desaparecer (haría falta para volver)."""
    si = bn in _apps_con_sesion(E_CAPTURE) or (_en_llamada.get(bn, False) and bn in _apps_con_sesion(E_RENDER))
    _en_llamada[bn] = si
    return si


def _run(fn, *a):
    if not HAVE_AUDIO:
        return None
    return _pool.submit(fn, *a).result(timeout=5)


def state(hint_app="", hint_exe="", include_app=False):
    return _run(_get_state, hint_app, hint_exe, include_app) or {}


def set_volume(pct):
    return _run(_set_volume, pct)


def toggle_mute():
    return _run(_toggle_mute)


def toggle_mic(muted=None):
    return _run(_set_mic, muted)


def mixer_state():
    return _run(lambda: {**_get_state(), "devices": _list_devices(), "inputs": _list_devices(E_CAPTURE),
                         "apps": _list_sessions()}) or {"devices": [], "inputs": [], "apps": []}


def in_call(bn):
    return bool(HAVE_AUDIO and _run(_in_call, bn))


def set_default_device(dev_id):
    return _run(_set_default_device, dev_id)


def cycle_output():
    return _run(_cycle_output)


def set_app_volume(pid, pct):
    return _run(_set_app_volume, pid, pct)


def set_media_volume(pct, hint_app="", hint_exe=""):
    def _do():
        match = _match_media_session(_session_entries(), hint_app, hint_exe)
        if not match:
            return None
        _set_app_volume(match["pid"], pct)
        match["volume"] = round(max(0.0, min(100.0, float(pct))))
        return match
    return _run(_do)


def set_app_mute(pid, muted=None):
    return _run(_set_app_mute, pid, muted)


# ---------- niveles en vivo (para el halo del micro y las barras de la pestaña Llamadas) ----------
_meters = {"t": 0.0, "out": None, "mic": None}


def _meter(flow):
    from pycaw.pycaw import IAudioMeterInformation
    dev = AudioUtilities.GetDeviceEnumerator().GetDefaultAudioEndpoint(flow, 1)
    return dev.Activate(IAudioMeterInformation._iid_, CLSCTX_ALL, None).QueryInterface(IAudioMeterInformation)


def _levels():
    now = time.time()
    # el dispositivo por defecto puede cambiar: se vuelve a pedir cada 5 s
    if now - _meters["t"] > 5.0:
        for k, flow in (("out", E_RENDER), ("mic", E_CAPTURE)):
            try:
                _meters[k] = _meter(flow)
            except Exception:
                _meters[k] = None
        _meters["t"] = now
    res = {}
    for k in ("out", "mic"):
        m = _meters[k]
        try:
            res[k] = round(float(m.GetPeakValue()), 3) if m else 0.0
        except Exception:
            _meters["t"] = 0.0
            res[k] = 0.0
    return res


def levels():
    """Pico actual (0..1) de la salida y del micrófono por defecto. Muy barato: se puede pedir ~12 veces/s."""
    return _run(_levels) or {"out": 0.0, "mic": 0.0}
