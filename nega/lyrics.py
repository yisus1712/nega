"""Letras sincronizadas desde LRCLIB (base de datos libre). Solo si las activas."""
import json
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


_KEY = re.compile(r"^(\s*)(- )?([a-z_]+):(?: (.*))?$")


def _scalar(v):
    v = (v or "").strip()
    if len(v) >= 2 and v[0] == v[-1] == "'":
        return v[1:-1].replace("''", "'")
    if len(v) >= 2 and v[0] == v[-1] == '"':
        try:
            return json.loads(v)
        except ValueError:
            return v[1:-1]
    return v


def parse_wordsync(doc):
    """Lee el «lyricsfile» de LRCLIB (YAML sencillo, sin depender de PyYAML).

    Devuelve [{"t": s, "end": s, "text": str, "words": [[s, palabra], ...]}, ...] o [].
    """
    items = []          # pila plana de dicts: líneas y palabras
    lines = []
    in_lines = False
    line_ind = None
    cur_line = cur_word = None
    last = None         # (dict, clave) del último valor, para líneas de continuación
    for raw in (doc or "").splitlines():
        if not raw.strip():
            continue
        m = _KEY.match(raw)
        if not m:
            if last is not None:                      # texto largo partido en varias líneas
                d, k = last
                d[k] = (d.get(k, "") + " " + raw.strip()).strip()
            continue
        ind, dash, key, val = len(m.group(1)), bool(m.group(2)), m.group(3), m.group(4) or ""
        if ind == 0 and not dash:
            in_lines = key == "lines"
            last = None
            continue
        if not in_lines:
            continue
        if dash:
            if line_ind is None or ind <= line_ind:
                line_ind = ind
                cur_line = {"words": []}
                lines.append(cur_line)
                cur_word = None
                target = cur_line
            else:
                cur_word = {}
                cur_line["words"].append(cur_word)
                target = cur_word
        else:
            target = cur_word if (cur_word is not None and ind > line_ind + 2) else cur_line
        if target is None:
            continue
        if key == "words":
            cur_word = None
            last = None
            continue
        target[key] = val
        last = (target, key)
    out = []
    for ln in lines:
        try:
            t = int(_scalar(ln.get("start_ms", ""))) / 1000
        except ValueError:
            continue
        try:
            end = int(_scalar(ln.get("end_ms", ""))) / 1000
        except ValueError:
            end = None
        words = []
        for w in ln.get("words", []):
            try:
                words.append([int(_scalar(w.get("start_ms", ""))) / 1000, _scalar(w.get("text", ""))])
            except ValueError:
                pass
        text = _scalar(ln.get("text", "")) or "".join(x[1] for x in words).strip()
        out.append({"t": round(t, 3), "end": round(end, 3) if end else None, "text": text.strip(),
                    "words": [[round(a, 3), b] for a, b in words if b.strip()]})
    out.sort(key=lambda x: x["t"])
    return out


def _norm(s):
    return re.sub(r"[^a-z0-9]+", " ", (s or "").lower()).strip()


def _result_from(key, data):
    res = {"key": key, "synced": parse(data.get("syncedLyrics")),
           "plain": data.get("plainLyrics") or "", "instrumental": bool(data.get("instrumental"))}
    ws = parse_wordsync(data.get("lyricsfile")) if data.get("lyricsfile") else []
    if ws and any(x["words"] for x in ws):
        # con palabras sincronizadas: las frases salen de ahí y cada una lleva sus palabras
        res["synced"] = [[x["t"], x["text"]] for x in ws]
        res["words"] = [x["words"] or None for x in ws]
        res["ends"] = [x["end"] for x in ws]
    return res


async def _wordsync_alt(s, media, dur, need_synced=False):
    """Busca otra versión de la misma canción con letra palabra a palabra («Word Synced»).
    Con need_synced (la versión encontrada solo trae letra sin tiempos) también vale una con
    tiempos por frase, que siempre es mejor que una letra quieta."""
    title = _clean_title(media.get("title") or "")
    artist = (media.get("artist") or "").split(",")[0].strip()
    async with s.get(SEARCH_API, params={"q": f"{title} {artist}".strip()}) as r:
        if r.status != 200:
            return None
        hits = await r.json()
    if not isinstance(hits, list):
        return None
    nt, na = _norm(title), _norm(artist)
    synced_only = None
    for h in hits:
        if dur > 20 and (not h.get("duration") or abs(float(h["duration"]) - dur) > 3):
            continue
        ht, ha = _norm(h.get("trackName")), _norm(h.get("artistName"))
        if not nt or not ht.startswith(nt):
            continue
        if na and na not in ha and ha not in na:
            continue
        if h.get("hasWordSync") and h.get("lyricsfile"):
            return h
        if need_synced and synced_only is None and h.get("syncedLyrics"):
            synced_only = h
    return synced_only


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
            if data and not data.get("hasWordSync") and not data.get("instrumental"):
                try:
                    alt = await _wordsync_alt(s, media, dur, need_synced=not data.get("syncedLyrics"))
                    if alt:
                        data = alt
                except Exception:
                    pass
        if data:
            result = _result_from(key, data)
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
