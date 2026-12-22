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


# otras grabaciones de la misma canción: su letra no va al mismo compás
_OTRA = re.compile(r"\b(live|directo|en vivo|remix|karaoke|cover|instrumental|acoustic|acustic[oa]|sped up|slowed|nightcore|parody|parodia|demo)\b", re.I)


def _desfase(data, filas):
    """Segundos (mediana) entre las frases iguales de dos letras; None si no se parecen."""
    base = {}
    for t, x in parse(data.get("syncedLyrics")):
        base.setdefault(_norm(x), t)
    d = sorted(f["t"] - base[_norm(f["text"])] for f in filas if _norm(f["text"]) and _norm(f["text"]) in base)
    return d[len(d) // 2] if len(d) >= 3 else None


def _elige_wordsync(hits, title, artist, dur, data=None, need_synced=False):
    """De los resultados de LRCLIB, el mejor con letra palabra a palabra: misma canción, misma
    duración y al mismo compás que la letra que ya se tenía. Devuelve (resultado, solo_por_frases)."""
    nt, na = _norm(title), _norm(artist)
    buenos, frases = [], None
    for h in hits if isinstance(hits, list) else []:
        falta = abs(float(h.get("duration") or 0) - dur) if dur > 20 else 0
        if falta > 3:
            continue
        nombre = h.get("trackName") or ""
        ht, ha = _norm(nombre), _norm(h.get("artistName"))
        # muchas vienen como «Artista - Título»
        if not nt or not (ht.startswith(nt) or (na and f"{na} {nt}" in ht)):
            continue
        if na and na not in ha and (not ha or ha not in na) and na not in ht:
            continue
        if _OTRA.search(nombre) and not _OTRA.search(title):
            continue
        if h.get("hasWordSync") and h.get("lyricsfile"):
            buenos.append((round(falta), ht != nt, h))
        elif need_synced and frases is None and h.get("syncedLyrics"):
            frases = h
    for _, _, h in sorted(buenos, key=lambda x: x[:2]):
        filas = parse_wordsync(h.get("lyricsfile"))
        if not any(f["words"] for f in filas):
            continue
        if data and abs(_desfase(data, filas) or 0) > 0.8:
            continue
        return h, None
    return None, frases


async def _wordsync_alt(s, media, dur, need_synced=False, data=None):
    """Busca otra versión de la misma canción con letra palabra a palabra («Word Synced»).
    Con need_synced (la versión encontrada solo trae letra sin tiempos) también vale una con
    tiempos por frase, que siempre es mejor que una letra quieta."""
    title = _clean_title(media.get("title") or "")
    artist = (media.get("artist") or "").split(",")[0].strip()
    frases = None
    # por título y artista salen versiones que la búsqueda libre no enseña, y al revés
    for q in ({"track_name": title, "artist_name": artist}, {"q": f"{title} {artist}".strip()}):
        if not all(q.values()):
            continue
        async with s.get(SEARCH_API, params=q) as r:
            if r.status != 200:
                continue
            hits = await r.json()
        h, f = _elige_wordsync(hits, title, artist, dur, data, need_synced)
        if h:
            return h
        frases = frases or f
    return frases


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
                    alt = await _wordsync_alt(s, media, dur, need_synced=not data.get("syncedLyrics"), data=data)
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
