"""Muestrea los procesos de Nega (CPU real por delta de cpu_times, RAM privada de Windows).

Uso:
    python scripts/perf_probe.py --seconds 120 --label base_reposo

CPU: delta de cpu_times / intervalo (100 % = un núcleo completo; se puede pasar de 100).
RAM: uss = working set privado (lo que muestra el Administrador de tareas),
     rss = working set total (incluye páginas compartidas), priv = memoria privada comprometida.
"""
from __future__ import annotations

import argparse
import csv
import json
import os
import statistics as st
import sys
import time
import urllib.request
from pathlib import Path

import psutil

PORT = 8765


def perfstats(reset: bool = False) -> dict:
    url = f"http://127.0.0.1:{PORT}/api/local/perfstats" + ("?reset=1" if reset else "")
    try:
        with urllib.request.urlopen(url, timeout=3) as r:
            return json.load(r)
    except Exception as e:
        return {"error": str(e)}


def classify(p: psutil.Process) -> str | None:
    try:
        exe = (p.exe() or "")
        cmd = " ".join(p.cmdline() or [])
    except (psutil.AccessDenied, psutil.NoSuchProcess):
        return None
    low = (exe + " " + cmd).lower()
    if "perf_probe" in low:
        return None
    if not ("programs\\nega" in low or "programs/nega" in low or "\\nega\\" in low):
        return None
    if "--type=renderer" in cmd:
        return "electron_renderer"
    if "--type=gpu-process" in cmd:
        return "electron_gpu"
    if "--type=utility" in cmd:
        return "electron_utility"
    if "--type=" in cmd:
        return "electron_other"
    if "-m nega.watchdog" in cmd:
        return "watchdog"
    if "-m nega" in cmd:
        return "backend"
    if "electron\\dist\\nega.exe" in low:
        return "electron_main"
    if exe.lower().endswith("nega.exe"):
        return "launcher"
    return "other"


def discover() -> dict[int, tuple[psutil.Process, str]]:
    out = {}
    for p in psutil.process_iter():
        cat = classify(p)
        if cat:
            out[p.pid] = (p, cat)
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--seconds", type=int, default=120)
    ap.add_argument("--interval", type=float, default=2.0)
    ap.add_argument("--label", default="medicion")
    ap.add_argument("--csv", default="")
    ap.add_argument("--json", default="")
    ap.add_argument("--note", default="")
    a = ap.parse_args()

    csv_path = Path(a.csv or f"perf/{a.label}.csv")
    json_path = Path(a.json or f"perf/{a.label}.json")
    csv_path.parent.mkdir(parents=True, exist_ok=True)

    before = perfstats(reset=True)
    procs = discover()
    last: dict[int, tuple[float, float]] = {}
    for pid, (p, _) in procs.items():
        try:
            ct = p.cpu_times()
            last[pid] = (ct.user + ct.system, time.time())
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass

    rows: list[dict] = []
    t0 = time.time()
    print(f"[{a.label}] muestreando {a.seconds}s cada {a.interval}s...", flush=True)
    while time.time() - t0 < a.seconds:
        time.sleep(a.interval)
        tick = round(time.time() - t0, 1)
        now = time.time()
        if not procs or int(now - t0) % 30 == 0:
            procs = discover()
        cur = []
        for pid, (p, cat) in list(procs.items()):
            try:
                ct = p.cpu_times()
                tot = ct.user + ct.system
                prev = last.get(pid)
                cpu = 0.0
                if prev and now > prev[1]:
                    cpu = (tot - prev[0]) / (now - prev[1]) * 100
                last[pid] = (tot, now)
                mi = p.memory_info()
                fi = None
                try:
                    fi = p.memory_full_info()
                except (psutil.AccessDenied, NotImplementedError):
                    pass
                uss = float(getattr(fi, "uss", 0)) / (1024 * 1024) if fi else 0.0
                cur.append({
                    "t": tick, "pid": pid, "cat": cat, "name": p.name(),
                    "cpu": round(max(0.0, cpu), 2),
                    "uss": round(uss, 1),
                    "rss": round(mi.rss / (1024 * 1024), 1),
                    "priv": round(float(getattr(mi, "private", 0)) / (1024 * 1024), 1),
                    "threads": p.num_threads(),
                    "handles": (p.num_handles() if os.name == "nt" else 0),
                })
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                procs.pop(pid, None)
                last.pop(pid, None)
        rows.extend(cur)
        rows.append({
            "t": tick, "pid": 0, "cat": "TOTAL", "name": f"({len(cur)} procs)",
            "cpu": round(sum(r["cpu"] for r in cur), 2),
            "uss": round(sum(r["uss"] for r in cur), 1),
            "rss": round(sum(r["rss"] for r in cur), 1),
            "priv": round(sum(r["priv"] for r in cur), 1),
            "threads": sum(r["threads"] for r in cur), "handles": sum(r["handles"] for r in cur),
        })

    after = perfstats()
    elapsed = max(1.0, time.time() - t0)

    with csv_path.open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)

    per_cat = {}
    for c in sorted({r["cat"] for r in rows}):
        us = [r["cpu"] for r in rows if r["cat"] == c]
        pr = [r["uss"] for r in rows if r["cat"] == c]
        rs = [r["rss"] for r in rows if r["cat"] == c]
        cm = [r["priv"] for r in rows if r["cat"] == c]
        per_cat[c] = {
            "cpu_mean": round(st.mean(us), 3), "cpu_median": round(st.median(us), 3),
            "cpu_max": round(max(us), 2), "cpu_p95": round(sorted(us)[max(0, int(len(us) * 0.95) - 1)], 2),
            "uss_mean": round(st.mean(pr), 1), "uss_max": round(max(pr), 1),
            "rss_mean": round(st.mean(rs), 1), "priv_mean": round(st.mean(cm), 1),
            "pids": sorted({r["pid"] for r in rows if r["cat"] == c}),
        }

    per_pid = {}
    for r in rows:
        if r["cat"] == "TOTAL":
            continue
        k = f'{r["pid"]} {r["cat"]}'
        per_pid.setdefault(k, {"cpu": [], "uss": []})
        per_pid[k]["cpu"].append(r["cpu"])
        per_pid[k]["uss"].append(r["uss"])
    per_proc = {k: {"cpu_mean": round(st.mean(v["cpu"]), 3), "cpu_max": round(max(v["cpu"]), 2),
                    "uss_mean": round(st.mean(v["uss"]), 1)}
                for k, v in per_pid.items()}

    http_delta = (after.get("http", 0) or 0) - (before.get("http", 0) or 0)
    ws_delta = (after.get("ws", 0) or 0) - (before.get("ws", 0) or 0)
    summary = {
        "label": a.label, "note": a.note, "seconds": round(elapsed, 1), "interval": a.interval,
        "started": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t0)),
        "per_cat": per_cat, "per_proc": per_proc,
        "http_requests": http_delta, "http_per_min": round(http_delta / elapsed * 60, 1),
        "ws_messages": ws_delta, "ws_per_min": round(ws_delta / elapsed * 60, 1),
        "top_paths": (after.get("paths") or [])[:12],
        "ram_samples_total": [r["uss"] for r in rows if r["cat"] == "TOTAL"],
    }
    json_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({k: v for k, v in summary.items() if k != "ram_samples_total"}, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
