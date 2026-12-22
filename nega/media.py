"""Lo que suena en el PC (cualquier app que avise a Windows) y sus controles."""
import asyncio
import time
from . import winput

try:
    from winrt.windows.media.control import (
        GlobalSystemMediaTransportControlsSessionManager as _Manager,
    )
    HAVE_WINRT = True
except Exception:  # pragma: no cover
    HAVE_WINRT = False

try:
    from winrt.windows.storage.streams import DataReader, Buffer, InputStreamOptions
    HAVE_STREAMS = True
except Exception:  # pragma: no cover
    HAVE_STREAMS = False

_mgr = None
_art = {"key": None, "data": None}
_exe_cache = {}
_exe_miss = {}
_last_good = {"t": 0.0, "src": "", "data": None}
_ultima = {"src": ""}  # la app que sonaba: en pausa sigue mandando ella, no la que Windows ponga delante


def _resolve_exe(src_id):
    raw = (src_id or "").split("!")[-1].strip()
    if not raw:
        return ""
    stem = raw.lower().replace(".exe", "")
    if stem in _exe_cache:
        return _exe_cache[stem]
    now = time.time()
    if now - _exe_miss.get(stem, 0.0) < 30.0:
        return ""
    try:
        import psutil
        for p in psutil.process_iter(["name", "exe"]):
            nm = (p.info.get("name") or "").lower().replace(".exe", "")
            ex = p.info.get("exe") or ""
            if not ex:
                continue
            exact = (nm == stem)
            fuzzy = (len(stem) >= 4 and len(nm) >= 4 and stem not in ("app", "main") and (stem in nm or nm in stem))
            if exact or fuzzy:
                if len(_exe_cache) > 64:
                    _exe_cache.clear()
                _exe_cache[stem] = ex
                return ex
    except Exception:
        pass
    _exe_miss[stem] = now
    return ""


def _match_app(src, mode, apps):
    if mode == "any" or not apps:
        return True
    s = (src or "").lower()
    tokens = [a.strip().lower() for a in (apps if isinstance(apps, list) else str(apps).split(",")) if a.strip()]
    if not tokens:
        return True
    hit = any(t in s for t in tokens)
    return hit if mode == "only" else (not hit)


def _src(s):
    return getattr(s, "source_app_user_model_id", "") or ""


def _estado(s):
    try:
        return int(s.get_playback_info().playback_status)
    except Exception:
        return -1


def _nombre(src):
    return src.split("!")[-1].replace(".exe", "").strip().lower()


async def _session_de(app, filter_mode="any", filter_apps=""):
    """La sesión de la app que enseña la isla; sin ella, la de siempre."""
    s = await _session(filter_mode, filter_apps)
    quiere = _nombre(str(app or ""))
    if not quiere or (s and _nombre(_src(s)) == quiere) or _mgr is None:
        return s
    try:
        for otra in list(_mgr.get_sessions() or []):
            if _nombre(_src(otra)) == quiere and _match_app(_src(otra), filter_mode, filter_apps):
                return otra
    except Exception:
        pass
    return s


async def _session(filter_mode="any", filter_apps=""):
    s = await _elige_session(filter_mode, filter_apps)
    if s and _estado(s) == 4:
        _ultima["src"] = _src(s)
    return s


async def _elige_session(filter_mode="any", filter_apps=""):
    global _mgr
    if not HAVE_WINRT:
        return None
    for attempt in range(2):
        try:
            if _mgr is None:
                _mgr = await _Manager.request_async()
            cur = _mgr.get_current_session()
            if cur and _match_app(getattr(cur, "source_app_user_model_id", ""), filter_mode, filter_apps):
                try:
                    if int(cur.get_playback_info().playback_status) == 4:
                        return cur
                except Exception:
                    pass
            sessions = [s for s in list(_mgr.get_sessions() or [])
                        if _match_app(getattr(s, "source_app_user_model_id", ""), filter_mode, filter_apps)]
            for s in sessions:
                try:
                    if int(s.get_playback_info().playback_status) == 4:
                        return s
                except Exception:
                    pass
            for s in sessions:
                if _ultima["src"] and _src(s) == _ultima["src"] and _estado(s) not in (-1, 0, 3):
                    return s
            if cur and _match_app(getattr(cur, "source_app_user_model_id", ""), filter_mode, filter_apps):
                try:
                    if int(cur.get_playback_info().playback_status) not in (0, 3):
                        return cur
                except Exception:
                    return cur
            for s in sessions:
                try:
                    if int(s.get_playback_info().playback_status) not in (0, 3):
                        return s
                except Exception:
                    pass
            return None
        except Exception:
            _mgr = None
            if attempt == 1:
                return None
    return None


def _secs(v):
    sec = 0.0
    try:
        sec = float(v.total_seconds())
    except Exception:
        try:
            sec = float(v.duration) / 1e7
        except Exception:
            return 0.0
    if sec < 0 or sec > 172800:  # ignora TimeSpan.MaxValue (~9e11 s)
        return 0.0
    return round(sec, 1)


async def now_playing(filter_mode="any", filter_apps=""):
    global _mgr
    for attempt in range(2):
        try:
            s = await _session(filter_mode, filter_apps)
            if not s:
                return None
            src = getattr(s, "source_app_user_model_id", "") or ""
            props = await s.try_get_media_properties_async()
            info = s.get_playback_info()
            tl = s.get_timeline_properties()
            playing = int(info.playback_status) == 4
            title = (props.title or "").strip()
            if not title:
                if playing and _last_good["data"] and _last_good["src"] == src and time.time() - _last_good["t"] < 2.5:
                    return _last_good["data"]
                return None
            key = f"{title}|{props.artist}"
            if _art["key"] != key or (_art["data"] is None and props.thumbnail):
                _art["key"], _art["data"] = key, await _read_thumb(props.thumbnail)
            start_s = _secs(getattr(tl, "start_time", 0))
            end_s = _secs(tl.end_time)
            dur = max(0.0, round(end_s - start_s, 1)) if end_s > start_s else end_s
            pos = max(0.0, round(_secs(tl.position) - start_s, 1))
            if playing:
                try:
                    lut = getattr(tl, "last_updated_time", None)
                    if lut is not None:
                        from datetime import datetime, timezone
                        delta = (datetime.now(timezone.utc) - lut).total_seconds()
                        if 0.0 <= delta <= 3600.0:
                            pos = round(min(dur, pos + delta) if dur > 0 else (pos + delta), 2)
                except Exception:
                    pass
            res = {
                "title": title,
                "artist": props.artist or "",
                "album": props.album_title or "",
                "app": src.split("!")[-1].replace(".exe", ""),
                "exe": _resolve_exe(src),
                "playing": playing,
                "position": pos,
                "posAt": round(time.time(), 3),
                "duration": dur,
                "hasArt": bool(_art["data"]),
                "artKey": abs(hash(key)) % 10**8,
            }
            _last_good["t"] = time.time()
            _last_good["src"] = src
            _last_good["data"] = res
            return res
        except Exception:
            _mgr = None
            if attempt == 1:
                return None
    return None


async def _read_thumb(ref):
    if not ref or not HAVE_STREAMS:
        return None
    stream = None
    reader = None
    try:
        stream = await ref.open_read_async()
        size = int(stream.size)
        if not size or size > 5_000_000:
            return None
        buf = Buffer(size)
        res = await stream.read_async(buf, size, InputStreamOptions.READ_AHEAD)
        if res and len(bytes(res)) == size:
            return bytes(res)
        reader = DataReader(stream.get_input_stream_at(0))
        loaded = await reader.load_async(size)
        out = bytearray(int(loaded))
        reader.read_bytes(out)
        return bytes(out) if out else None
    except Exception:
        if stream is not None:
            try:
                size = int(stream.size)
                if 0 < size <= 5_000_000:
                    reader = DataReader(stream.get_input_stream_at(0))
                    loaded = await reader.load_async(size)
                    out = bytearray(int(loaded))
                    reader.read_bytes(out)
                    return bytes(out) if out else None
            except Exception:
                pass
        return None
    finally:
        for obj in (reader, stream):
            if obj is not None:
                try:
                    obj.close()
                except Exception:
                    pass


def artwork():
    return _art["data"]


async def list_apps():
    """Devuelve nombres limpios de apps multimedia activas o abiertas en Windows."""
    global _mgr
    out = []
    if HAVE_WINRT:
        try:
            if _mgr is None:
                _mgr = await _Manager.request_async()
            for s in list(_mgr.get_sessions() or []):
                nm = (getattr(s, "source_app_user_model_id", "") or "").split("!")[-1].replace(".exe", "").strip()
                if nm and nm not in out:
                    out.append(nm)
        except Exception:
            pass
    try:
        import psutil
        known = {"spotify", "brave", "chrome", "msedge", "firefox", "opera", "vlc", "foobar2000", "musicbee", "itunes", "tidal", "applemusic"}
        seen = {x.lower() for x in out}
        for p in psutil.process_iter(["name"]):
            nm = (p.info.get("name") or "").replace(".exe", "").strip()
            if nm and nm.lower() in known and nm.lower() not in seen:
                seen.add(nm.lower())
                out.append(nm)
    except Exception:
        pass
    return out


async def _play_pausa(s, action, sin_teclas=False):
    """Deja la app sonando o en pausa. Algunas contestan «no» aunque obedezcan: antes de probar con la
    tecla multimedia se mira si ya está hecho, o la segunda orden desharía la primera."""
    antes = _estado(s)
    quiere = {"play": True, "pause": False}.get(action, antes != 4)
    if (antes == 4) == quiere:
        return True
    try:
        ok = bool(await (s.try_play_async() if quiere else s.try_pause_async()))
    except Exception:
        ok = False
    for _ in range(12):
        if (_estado(s) == 4) == quiere:
            return True
        await asyncio.sleep(0.05)
    if ok or sin_teclas:
        return ok
    winput.combo("playpause")
    return True


async def command(action, value=None, filter_mode="any", filter_apps="", app=""):
    """play/pause/toggle/next/prev/seek sobre `app` (la que enseña la isla); usa la sesión SMTC activa con respaldo a teclas multimedia."""
    s = None
    try:
        s = await _session_de(app, filter_mode, filter_apps)
    except Exception:
        s = None
    if s and action in ("play", "pause", "toggle"):
        return await _play_pausa(s, action, filter_mode == "only" and bool(filter_apps))
    try:
        if s:
            ok = False
            if action == "next":
                ok = bool(await s.try_skip_next_async())
            elif action == "prev":
                ok = bool(await s.try_skip_previous_async())
            elif action == "seek" and value is not None:
                return bool(await s.try_change_playback_position_async(int(float(value) * 10_000_000)))
            if ok:
                return True
    except Exception:
        pass
    if filter_mode == "only" and filter_apps:
        return False
    keys = {"toggle": "playpause", "play": "playpause", "pause": "playpause", "next": "next", "prev": "prev", "stop": "stop",
            "volup": "volup", "voldown": "voldown", "mute": "mute"}
    if action in keys:
        winput.combo(keys[action])
        return True
    return False
