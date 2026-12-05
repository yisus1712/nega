"""Datos reales para widgets configurables (clima ampliado, divisas, AQI, ping, webs, fotos, BT)."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import ipaddress
import json
import math
import os
import random
import re
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

_CACHE = {}
_CACHE_LOCK = threading.Lock()
_TTL = {
    "fx": 1800,
    "aqi": 900,
    "ping": 15,
    "webs": 45,
    "bt": 25,
    "geo": 3600,
}


def _cached(key, ttl, fn, fail_ttl=60):
    now = time.time()
    with _CACHE_LOCK:
        hit = _CACHE.get(key)
        if hit and (now - hit[0]) < hit[2]:
            return hit[1]
    val = fn()
    eff_ttl = ttl
    if isinstance(val, dict) and val.get("_err"):
        eff_ttl = min(ttl, fail_ttl)
    elif val is None:
        eff_ttl = min(ttl, fail_ttl)
    with _CACHE_LOCK:
        if len(_CACHE) > 96:
            _CACHE.clear()
        _CACHE[key] = (time.time(), val, eff_ttl)
    return val


def _fetch_json(url, timeout=3.0):
    req = urllib.request.Request(url, headers={"User-Agent": "Nega/1.0"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "ignore"))


def _city_parts(city):
    if isinstance(city, dict):
        return (str(city.get("name") or "").strip(), city.get("lat"), city.get("lon"))
    return (str(city or "").strip(), None, None)


def geolocate_city():
    def _go():
        try:
            d = _fetch_json("https://ipapi.co/json/", timeout=2.5)
            city = (d.get("city") or "").strip()
            lat, lon = d.get("latitude"), d.get("longitude")
            if city and lat is not None and lon is not None:
                return {"city": city, "lat": float(lat), "lon": float(lon)}
        except Exception:
            pass
        return {"city": "", "lat": None, "lon": None, "_err": True}
    res = _cached("geo", _TTL["geo"], _go)
    return {k: v for k, v in res.items() if k != "_err"}


def _resolve_coords(city):
    q, lat, lon = _city_parts(city)
    if lat is not None and lon is not None:
        return float(lat), float(lon), q or "Local"
    if q:
        try:
            g = _fetch_json(
                f"https://geocoding-api.open-meteo.com/v1/search?name={urllib.parse.quote(q)}&count=1&language=es",
                timeout=2.5,
            )
            r0 = (g.get("results") or [None])[0]
            if r0 and r0.get("latitude") is not None:
                return float(r0["latitude"]), float(r0["longitude"]), r0.get("name") or q
        except Exception:
            pass
    g = geolocate_city()
    if g.get("lat") is not None and g.get("lon") is not None:
        return float(g["lat"]), float(g["lon"]), g.get("city") or q or "Local"
    return None, None, q or "Local"


def air_quality(city=""):
    q, lat0, lon0 = _city_parts(city)
    ck = f"aqi:{q.lower()}:{lat0}:{lon0}"

    def _go():
        lat, lon, label = _resolve_coords(city)
        if lat is None or lon is None:
            return {"city": label, "aqi": None, "level": "--", "pm25": None, "uv": None, "lat": None, "lon": None, "_err": True}
        try:
            aq = _fetch_json(
                f"https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat}&longitude={lon}"
                "&current=european_aqi,pm2_5,pm10,uv_index",
                timeout=3.0,
            )
            cur = aq.get("current") or {}
            aqi = int(round(cur.get("european_aqi") or 0))
            lvl = "Buena" if aqi <= 20 else ("Razonable" if aqi <= 40 else ("Moderada" if aqi <= 60 else "Mala"))
            return {
                "city": label,
                "aqi": aqi,
                "level": lvl,
                "pm25": round(float(cur.get("pm2_5") or 0), 1),
                "pm10": round(float(cur.get("pm10") or 0), 1),
                "uv": round(float(cur.get("uv_index") or 0), 1),
                "lat": lat, "lon": lon,
            }
        except Exception:
            return {"city": label, "aqi": None, "level": "--", "pm25": None, "uv": None, "lat": lat, "lon": lon, "_err": True}
    res = _cached(ck, _TTL["aqi"], _go)
    return {k: v for k, v in res.items() if k != "_err"}


def sun_moon(city=""):
    q, lat0, lon0 = _city_parts(city)
    lat, lon, label = _cached(f"loc:{q.lower()}:{lat0}:{lon0}", _TTL["aqi"], lambda: _resolve_coords(city))
    now = datetime.now(timezone.utc)
    # Fase lunar aproximada (ciclo sinódico 29.530588d desde luna nueva conocida 2000-01-06 18:14 UTC)
    ref = datetime(2000, 1, 6, 18, 14, tzinfo=timezone.utc)
    days = (now - ref).total_seconds() / 86400.0
    cycle = 29.53058867
    phase = (days % cycle) / cycle
    illum = int(round((1 - math.cos(2 * math.pi * phase)) * 50))
    if phase < 0.06 or phase > 0.94:
        mname = "Luna nueva"
    elif phase < 0.22:
        mname = "Creciente"
    elif phase < 0.28:
        mname = "Cuarto creciente"
    elif phase < 0.44:
        mname = "Gibosa creciente"
    elif phase < 0.56:
        mname = "Luna llena"
    elif phase < 0.72:
        mname = "Gibosa menguante"
    elif phase < 0.78:
        mname = "Cuarto menguante"
    else:
        mname = "Menguante"

    def _srss():
        if lat is None or lon is None:
            return {"sunrise": "--:--", "sunset": "--:--", "_err": True}
        try:
            d = _fetch_json(
                f"https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}"
                "&daily=sunrise,sunset&timezone=auto&forecast_days=1",
                timeout=3.0,
            )
            dy = d.get("daily") or {}
            sr = ((dy.get("sunrise") or [""])[0] or "").split("T")[-1][:5]
            ss = ((dy.get("sunset") or [""])[0] or "").split("T")[-1][:5]
            return {"sunrise": sr or "--:--", "sunset": ss or "--:--"}
        except Exception:
            return {"sunrise": "--:--", "sunset": "--:--", "_err": True}

    loc_key = f"sr:{lat:.2f},{lon:.2f}" if (lat is not None and lon is not None) else "sr:none"
    ss = _cached(loc_key, 3600, _srss)
    return {
        "city": label,
        "sunrise": ss["sunrise"],
        "sunset": ss["sunset"],
        "moon": mname,
        "illum": illum,
        "phase": round(phase, 2),
    }


def currencies(cfg="USD: EUR, GBP"):
    def _go():
        base = "USD"
        targets = ["EUR", "GBP"]
        if ":" in (cfg or ""):
            b, rhs = cfg.split(":", 1)
            base = (b.strip() or "USD").upper()[:5]
            ts = [x.strip().upper()[:5] for x in rhs.split(",") if x.strip()]
            if ts:
                targets = ts[:4]
        try:
            to_q = ",".join(t for t in targets if t != base)
            if not to_q:
                return {"base": base, "rates": {base: 1.0}}
            d = _fetch_json(
                f"https://api.frankfurter.app/latest?from={urllib.parse.quote(base)}&to={urllib.parse.quote(to_q)}",
                timeout=3.0,
            )
            rates = d.get("rates") or {}
            return {"base": base, "rates": {k: round(float(v), 4) for k, v in rates.items()}}
        except Exception:
            return {"base": base, "rates": {}}
    return _cached(f"fx:{cfg}", _TTL["fx"], _go)


def _is_public_host(url):
    try:
        u = urllib.parse.urlparse(url)
        if u.scheme not in ("http", "https") or not u.hostname:
            return False
        for _, _, _, _, sa in socket.getaddrinfo(u.hostname, None):
            ip = ipaddress.ip_address(sa[0])
            if ip.is_loopback or ip.is_link_local or ip.is_private or ip.is_reserved or ip.is_multicast:
                return False
        return True
    except Exception:
        return False


def ping_host(host="1.1.1.1"):
    h = (host or "1.1.1.1").strip()[:64]
    if h.startswith("-") or not re.fullmatch(r"[A-Za-z0-9.\-:]+", h):
        return {"host": h, "ok": False, "ms": None}
    def _go():
        try:
            r = subprocess.run(
                ["ping", "-n", "1", "-w", "900", h],
                capture_output=True, text=True, encoding="utf-8", errors="replace",
                timeout=2.0, creationflags=0x08000000,
            )
            out = r.stdout + r.stderr
            m = re.search(r"(?:tiempo|time|ms)?\s*[=<]\s*(\d+)\s*ms", out, re.I)
            if r.returncode == 0 and m:
                return {"host": h, "ok": True, "ms": int(m.group(1))}
        except Exception:
            pass
        return {"host": h, "ok": False, "ms": None, "_err": True}
    res = _cached(f"ping:{h}", _TTL["ping"], _go, fail_ttl=5)
    return {k: v for k, v in res.items() if k != "_err"}


def check_webs(raw=""):
    urls = [u.strip() for u in re.split(r"[\n;]+", raw or "") if u.strip()][:5]
    if not urls:
        return []
    def _go():
        out = []
        for u in urls:
            target = u if u.startswith(("http://", "https://")) else "https://" + u
            if not _is_public_host(target):
                out.append({"url": u, "ok": False, "code": 0, "ms": 0})
                continue
            t0 = time.perf_counter()
            try:
                req = urllib.request.Request(target, method="HEAD", headers={"User-Agent": "Nega/1.0"})
                with urllib.request.urlopen(req, timeout=2.5) as r:
                    ms = int((time.perf_counter() - t0) * 1000)
                    out.append({"url": u, "ok": 200 <= r.status < 400, "code": r.status, "ms": ms})
            except urllib.error.HTTPError as he:
                if he.code in (405, 501):
                    try:
                        req2 = urllib.request.Request(target, method="GET", headers={"User-Agent": "Nega/1.0"})
                        with urllib.request.urlopen(req2, timeout=2.5) as r2:
                            ms = int((time.perf_counter() - t0) * 1000)
                            out.append({"url": u, "ok": 200 <= r2.status < 400, "code": r2.status, "ms": ms})
                            continue
                    except Exception:
                        pass
                ms = int((time.perf_counter() - t0) * 1000)
                out.append({"url": u, "ok": False, "code": int(he.code or 0), "ms": ms})
            except Exception:
                out.append({"url": u, "ok": False, "code": 0, "ms": int((time.perf_counter() - t0) * 1000)})
        return out
    return _cached("webs:" + "|".join(urls), _TTL["webs"], _go)


def random_photo(folder=""):
    d = os.path.expanduser((folder or "").strip())
    if not d or not os.path.isdir(d):
        d = os.path.join(os.path.expanduser("~"), "Pictures")
    if not os.path.isdir(d):
        return None
    exts = (".jpg", ".jpeg", ".png", ".webp")
    imgs = []
    try:
        for root, _, files in os.walk(d):
            for fn in files:
                if fn.lower().endswith(exts):
                    p = os.path.join(root, fn)
                    if os.path.isfile(p):
                        imgs.append(p)
                        if len(imgs) >= 400:
                            return random.choice(imgs)
    except Exception:
        return None
    return random.choice(imgs) if imgs else None


def bluetooth_batteries():
    """Lee dispositivos inalámbricos/Bluetooth con batería (HID++, auriculares, Bluetooth PnP y bandeja)."""
    def _go():
        try:
            from . import periph_battery
            return periph_battery.read_all()
        except Exception:
            return []
    return _cached("bt", _TTL["bt"], _go)


def snapshot(cfg):
    active = cfg.get("widgets_active") or ["today", "focus", "weather", "stats"]
    tasks = {}
    if "aqi" in active:
        tasks["aqi"] = lambda: air_quality(cfg.get("weather_city", ""))
    if "sunmoon" in active:
        tasks["sunmoon"] = lambda: sun_moon(cfg.get("weather_city", ""))
    if "fx" in active:
        tasks["fx"] = lambda: currencies(cfg.get("fx_cfg", "USD: EUR, GBP"))
    if "ping" in active:
        tasks["ping"] = lambda: ping_host(cfg.get("ping_host", "1.1.1.1"))
    if "webs" in active:
        tasks["webs"] = lambda: check_webs(cfg.get("watch_urls", ""))
    if "batteries" in active:
        tasks["btBatteries"] = bluetooth_batteries
    if not tasks:
        return {}
    out = {}
    with ThreadPoolExecutor(max_workers=min(4, len(tasks))) as pool:
        futs = {k: pool.submit(fn) for k, fn in tasks.items()}
        for k, fut in futs.items():
            try:
                out[k] = fut.result(timeout=4.5)
            except Exception:
                pass
    return out
