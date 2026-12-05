"""Letras sincronizadas desde LRCLIB (base de datos libre). Solo si las activas."""
import re

import aiohttp

API = "https://lrclib.net/api/get"
SEARCH_API = "https://lrclib.net/api/search"
_cache = {}
_TS = re.compile(r"\[(\d+):(\d+(?:\.\d+)?)\]")


def _clean_title(t: str) -> str:
    s = re.sub(r"\s*[\(\[](?:remaster(?:ed)?|live|feat\.?|ft\.?|deluxe|version|edit|official|video|audio|lyrics?)[^\)\]]*[\)\]]", "", t or "", flags=re.I)
    s = re.sub(r"\s+-\s+(?:remaster(?:ed)?|radio edit|live|single version).*$", "", s, flags=re.I)
    return s.strip()


def parse(lrc):
    out = []
    for raw in (lrc or "").splitlines():
        line = raw.strip()
        tags = list(_TS.finditer(line))
        if not tags:
            continue
        txt = _TS.sub("", line).strip()
        for m in tags:
            out.append([round(int(m.group(1)) * 60 + float(m.group(2)), 2), txt])
    out.sort(key=lambda x: x[0])
    return out


async def fetch(media):
    """Devuelve {'key', 'synced': [[seg, texto]...], 'plain': str} o None."""
    if not media or not media.get("title"):
        return None
    key = f"{media.get('title')}|{media.get('artist') or ''}"
    if key in _cache:
        return _cache[key]
    params = {"track_name": media["title"], "artist_name": media.get("artist") or ""}
    if media.get("album"):
        params["album_name"] = media["album"]
    dur = float(media.get("duration") or 0)
    if 0 < dur <= 7200:
        params["duration"] = int(round(dur))
    result = None
    confirmed_miss = False
    try:
        timeout = aiohttp.ClientTimeout(total=10)
        async with aiohttp.ClientSession(timeout=timeout, headers={"User-Agent": "Nega/1.0"}) as s:
            data = None
            async with s.get(API, params=params) as r:
                if r.status == 200:
                    data = await r.json()
                elif r.status == 404:
                    confirmed_miss = True
                    if "album_name" in params or "duration" in params:
                        params.pop("album_name", None)
                        params.pop("duration", None)
                        async with s.get(API, params=params) as r2:
                            if r2.status == 200:
                                data = await r2.json()
                                confirmed_miss = False
                            elif r2.status != 404:
                                confirmed_miss = False
                elif r.status >= 429:
                    return None
            if not data and (confirmed_miss or params.get("artist_name")):
                q_params = {"track_name": _clean_title(media["title"]) or media["title"]}
                if media.get("artist"):
                    q_params["artist_name"] = media["artist"]
                async with s.get(SEARCH_API, params=q_params) as rs:
                    if rs.status == 200:
                        hits = await rs.json()
                        if isinstance(hits, list) and hits:
                            def _score(h):
                                if dur > 20 and h.get("duration") and abs(float(h["duration"]) - dur) > 15:
                                    return 9999
                                return (0 if h.get("syncedLyrics") else 100) + abs(float(h.get("duration") or dur) - dur)
                            ranked = sorted([h for h in hits if _score(h) < 9000], key=_score)
                            if ranked:
                                data = ranked[0]
                    elif rs.status >= 429:
                        return None
        if data:
            result = {"key": key, "synced": parse(data.get("syncedLyrics")),
                      "plain": data.get("plainLyrics") or "", "instrumental": bool(data.get("instrumental"))}
            confirmed_miss = True
    except Exception:
        return None
    if confirmed_miss or result is not None:
        if len(_cache) > 128:
            _cache.clear()
        _cache[key] = result
    return result


def line_at(lyr, pos):
    if not lyr or not lyr.get("synced"):
        return ""
    cur = ""
    for t, txt in lyr["synced"]:
        if t > pos:
            break
        cur = txt
    return cur
