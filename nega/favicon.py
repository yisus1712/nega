"""Icono de una web (para los accesos del Lanzador que son URLs).

Se pide a la propia web: se lee su página de inicio buscando <link rel="icon"/"apple-touch-icon">
y, si no hay, /favicon.ico. El resultado se guarda en datos/favicons para no volver a pedirlo.
Solo se usa con las URLs que el dueño del PC ha puesto en el Lanzador.
"""
import asyncio
import hashlib
import re
import time
import urllib.parse
from pathlib import Path

import aiohttp

MAX_HTML = 400 * 1024
MAX_ICON = 512 * 1024
_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36"
_LINK = re.compile(r"<link\b[^>]*>", re.I)
_ATTR = re.compile(r'([a-zA-Z-]+)\s*=\s*("([^"]*)"|\'([^\']*)\'|([^\s>]+))')
_locks = {}
_fail = {}


def _attrs(tag):
    return {m.group(1).lower(): (m.group(3) or m.group(4) or m.group(5) or "") for m in _ATTR.finditer(tag)}


def _candidates(html, base):
    out = []
    for tag in _LINK.findall(html):
        a = _attrs(tag)
        rel = a.get("rel", "").lower()
        href = a.get("href", "").strip()
        if not href or "icon" not in rel or "mask-icon" in rel:
            continue
        size = 0
        for s in a.get("sizes", "").lower().split():
            if "x" in s:
                try:
                    size = max(size, int(s.split("x")[0]))
                except ValueError:
                    pass
        if "apple-touch-icon" in rel:
            size = max(size, 180)
        if href.lower().endswith(".svg") or "svg" in a.get("type", ""):
            size = max(size, 96) - 1   # vale, pero mejor un png del mismo tamaño
        # el más cercano a 64-192 px es el que mejor se ve en un botón
        score = -abs(min(size or 32, 192) - 128)
        out.append((score, urllib.parse.urljoin(base, href)))
    out.sort(key=lambda x: -x[0])
    return [u for _, u in out]


def _kind(data):
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return "image/png"
    if data[:3] == b"\xff\xd8\xff":
        return "image/jpeg"
    if data[:4] == b"\x00\x00\x01\x00":
        return "image/x-icon"
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "image/webp"
    if data[:6] in (b"GIF87a", b"GIF89a"):
        return "image/gif"
    head = data[:300].lstrip().lower()
    if head.startswith(b"<svg") or (head.startswith(b"<?xml") and b"<svg" in data[:2000].lower()):
        return "image/svg+xml"
    return ""


async def _read(sess, url, limit):
    async with sess.get(url, allow_redirects=True) as r:
        if r.status != 200:
            return None, ""
        data = await r.content.read(limit + 1)
        if len(data) > limit:
            return None, ""
        return data, str(r.url)


async def _fetch(url):
    p = urllib.parse.urlsplit(url)
    origin = f"{p.scheme}://{p.netloc}"
    timeout = aiohttp.ClientTimeout(total=8)
    async with aiohttp.ClientSession(timeout=timeout, headers={"User-Agent": _UA}) as sess:
        cands = []
        for _ in range(3):   # algunas webs (YouTube) a veces devuelven una página sin iconos: se reintenta
            try:
                html, final = await _read(sess, url, MAX_HTML)
                if html:
                    cands = _candidates(html.decode("utf-8", "replace"), final or url)
            except Exception:
                pass
            if cands:
                break
        cands.append(origin + "/favicon.ico")
        for c in cands[:5]:
            if not c.startswith(("http://", "https://")):
                continue
            try:
                data, _ = await _read(sess, c, MAX_ICON)
            except Exception:
                continue
            if data and _kind(data):
                return data
    return None


def _file(cache_dir, url):
    host = urllib.parse.urlsplit(url).netloc.lower()
    return Path(cache_dir) / (hashlib.sha1(host.encode()).hexdigest()[:16] + ".bin")


async def get(url, cache_dir):
    """(bytes, content_type) o (None, '')"""
    f = _file(cache_dir, url)
    if f.is_file() and time.time() - f.stat().st_mtime < 14 * 86400:
        data = f.read_bytes()
        return data, _kind(data)
    key = f.name
    if time.time() - _fail.get(key, 0) < 600:
        return None, ""
    lock = _locks.setdefault(key, asyncio.Lock())
    async with lock:
        if f.is_file():
            data = f.read_bytes()
            return data, _kind(data)
        data = await _fetch(url)
        if not data:
            _fail[key] = time.time()
            return None, ""
        try:
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
        except OSError:
            pass
        return data, _kind(data)
