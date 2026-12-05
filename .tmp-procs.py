import psutil, collections

rows = []
for p in psutil.process_iter(["pid", "name", "exe", "memory_info"]):
    exe = (p.info.get("exe") or "")
    if "programs" in exe.lower() and "nega" in exe.lower():
        rows.append((p.info["name"], round(p.info["memory_info"].rss / 1048576), exe))
for name, mb, exe in sorted(rows):
    print(f"  {name:16s} {mb:5d} MB  {exe}")
print("total:", sum(r[1] for r in rows), "MB en", len(rows), "procesos")
print("por nombre:", dict(collections.Counter(r[0] for r in rows)))
