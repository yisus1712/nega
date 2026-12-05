import os, pathlib, zipfile

ROOT = pathlib.Path(".").resolve()
OLD = ROOT / "dist" / "Nega-Portable-1.2.0.zip"
NEW = ROOT / "dist" / "Nega-Portable-1.2.0.zip.tmp"
PREFIX = "Nega/"
EXTRA_DIRS = ("web", "nega")
changed = added = kept = 0

old = zipfile.ZipFile(OLD)
seen = set()
with zipfile.ZipFile(NEW, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as out:
    for info in old.infolist():
        name = info.filename
        if name.endswith("/"):
            continue
        rel = name[len(PREFIX):] if name.startswith(PREFIX) else name
        src = ROOT / rel
        seen.add(rel)
        data = None
        if src.is_file():
            data = src.read_bytes()
            changed += 1
        if data is None:
            data = old.read(name)
            kept += 1
        zi = zipfile.ZipInfo(name, date_time=info.date_time)
        zi.compress_type = zipfile.ZIP_DEFLATED
        zi.external_attr = info.external_attr
        out.writestr(zi, data)
    for d in EXTRA_DIRS:
        for p in sorted((ROOT / d).rglob("*")):
            if not p.is_file() or "__pycache__" in p.parts:
                continue
            rel = p.relative_to(ROOT).as_posix()
            if rel in seen:
                continue
            zi = zipfile.ZipInfo(PREFIX + rel, date_time=(2026, 12, 5, 18, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.external_attr = 0o644 << 16
            out.writestr(zi, p.read_bytes())
            added += 1
old.close()
os.replace(NEW, OLD)
print(f"ZIP listo: {changed} actualizados, {added} nuevos, {kept} intactos | {OLD.stat().st_size/1048576:.1f} MB")
