"""Actividades en directo para la isla: agentes de IA (/agent, Claude, Codex), descargas y exportaciones."""
import json
import os
import threading
import time
from pathlib import Path

import psutil

HOME = Path.home()
CLAUDE = HOME / ".claude" / "projects"
CODEX = HOME / ".codex" / "sessions"
ORCA_DIRS = (HOME / ".gemini" / "antigravity-cli" / "brain", HOME / ".gemini" / "antigravity" / "brain")
DOWNLOADS = HOME / "Downloads"
PARTIAL = (".crdownload", ".part", ".partial", ".download", ".opdownload")
RENDER_EXTS = (".mp4", ".mov", ".mkv", ".avi", ".webm", ".wav", ".flac", ".mp3", ".png", ".jpg", ".exr", ".zip")

TOOL_ES = {
    "Bash": "Ejecutando un comando", "PowerShell": "Ejecutando un comando", "run_command": "Ejecutando un comando",
    "Read": "Leyendo archivos", "read_file": "Leyendo archivos",
    "Edit": "Editando archivos", "edit_file": "Editando archivos", "MultiEdit": "Editando archivos",
    "Write": "Escribiendo archivos", "write_file": "Escribiendo archivos",
    "Grep": "Buscando en el código", "Glob": "Buscando archivos",
    "WebFetch": "Leyendo la web", "WebSearch": "Buscando en la web", "search_web": "Buscando en la web",
    "Agent": "Con un ayudante", "Task": "Con un ayudante", "invoke_subagent": "Con un ayudante",
    "TodoWrite": "Planificando", "update_steps": "Actualizando pasos", "NotebookEdit": "Editando un cuaderno",
    "ask_question": "Esperando tu respuesta",
}

_exe_cache = {"t": 0, "map": {}}
_EXE_LOCK = threading.Lock()


def _exe(name):
    """Ruta del .exe de una app abierta (para su icono)."""
    now = time.time()
    with _EXE_LOCK:
        if now - _exe_cache["t"] <= 6:
            return _exe_cache["map"].get(name.lower(), "")
    m = {}
    for p in psutil.process_iter(["name", "exe"]):
        try:
            n = (p.info["name"] or "").lower()
            if n and p.info["exe"]:
                # para Claude, mejor el icono de la app de escritorio que el del motor de línea de comandos
                if n in m and "claude-code" in m[n].lower() and "claude-code" not in p.info["exe"].lower():
                    m[n] = p.info["exe"]
                else:
                    m.setdefault(n, p.info["exe"])
        except Exception:
            pass
    with _EXE_LOCK:
        _exe_cache.update(t=time.time(), map=m)
        return m.get(name.lower(), "")


def _tail_lines(path, size=60000):
    with open(path, "rb") as f:
        f.seek(0, 2)
        end = f.tell()
        f.seek(max(0, end - size))
        data = f.read().decode("utf-8", "ignore")
    return data.splitlines()[1:] if end > size else data.splitlines()


def _ts(s):
    try:
        from datetime import datetime
        return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()
    except Exception:
        return None


def _tool_label(name):
    if name in TOOL_ES:
        return TOOL_ES[name]
    if name.startswith("mcp__"):
        parts = name.split("__")
        known = {"Claude_Browser": "Usando el navegador", "claude-in-chrome": "Usando Chrome", "hearthbot": "Escribiéndote",
                 "computer-use": "Usando el escritorio", "terminal": "Usando la terminal"}
        if len(parts) > 1 and parts[1] in known:
            return known[parts[1]]
        return "Usando " + (parts[1] if len(parts) > 1 else "una herramienta")
    return "Usando " + name


def _claude_session(path):
    lines = _tail_lines(path)
    status, cwd, started, last_role = None, None, None, None
    for raw in reversed(lines):
        try:
            e = json.loads(raw)
        except Exception:
            continue
        cwd = cwd or e.get("cwd")
        t = e.get("type")
        if t not in ("user", "assistant"):
            continue
        msg = e.get("message") or {}
        content = msg.get("content")
        if status is None:
            if t == "assistant":
                items = content if isinstance(content, list) else []
                tools = [c for c in items if isinstance(c, dict) and c.get("type") == "tool_use"]
                if tools:
                    status = _tool_label(tools[-1].get("name", ""))
                elif msg.get("stop_reason") == "end_turn":
                    status = "Listo"
                else:
                    status = "Escribiendo…"
            else:
                status = "Pensando…"
            last_role = t
        # inicio de la tarea: el último mensaje escrito por la persona (no resultados de herramientas)
        if t == "user" and not e.get("isMeta"):
            is_prompt = isinstance(content, str) or (
                isinstance(content, list) and any(isinstance(c, dict) and c.get("type") == "text" for c in content)
                and not any(isinstance(c, dict) and c.get("type") == "tool_result" for c in content))
            if is_prompt:
                started = _ts(e.get("timestamp", ""))
                break
    return status, cwd, started


def _orca_session(path):
    """Inspecciona el transcript.jsonl de Orca para mostrar qué está haciendo en directo."""
    lines = _tail_lines(path, size=90000)
    status, started, waiting, done, title = None, None, False, False, ""
    for raw in reversed(lines):
        try:
            e = json.loads(raw)
        except Exception:
            continue
        tp = e.get("type")
        if status is None:
            if tp == "PLANNER_RESPONSE":
                tcs = e.get("tool_calls") or []
                if tcs:
                    last_tc = (tcs[-1] or {}).get("name", "")
                    status = _tool_label(last_tc)
                    if last_tc == "ask_question":
                        waiting = True
                elif e.get("response") and e.get("status") == "DONE":
                    status, done = "Listo", True
                else:
                    status = "Pensando…"
            elif tp == "GENERIC":
                status = "Trabajando…"
            elif tp == "USER_INPUT":
                status = "Pensando…"
        if tp == "USER_INPUT":
            started = _ts(e.get("created_at", "")) or started
            raw_c = e.get("content") or ""
            if isinstance(raw_c, list):
                raw_c = " ".join(str(x.get("text") or "") for x in raw_c if isinstance(x, dict))
            lines_c = [
                ln.strip() for ln in str(raw_c).splitlines()
                if ln.strip()
                and not (ln.strip().startswith("<") and ln.strip().endswith(">"))
                and not ln.strip().startswith(("[Image ", "- C:/", "- D:/", "The current local time", "The user has uploaded", "You can embed"))
            ]
            txt = lines_c[0] if lines_c else ""
            if txt:
                title = txt[:40] + ("…" if len(txt) > 40 else "")
            break
    return status, title or "Sesión activa", started, waiting, done


_AGENT_LOCK = threading.Lock()
_EXPORT_LOCK = threading.Lock()
_CUSTOM_AGENTS = {}  # id -> activity dict + "updated"
_EXPORT_TRACK = {}  # path -> {"size": int, "mtime": float, "done_notified": bool}
_PENDING_EXPORTS = []


def push_agent_event(source="custom", name="Agente", event="working", detail="", session="", cwd="", hook_json=None):
    """Registra eventos de agentes externos (/agent) o hooks estilo Claude Code."""
    if isinstance(hook_json, dict) and hook_json:
        hk = (hook_json.get("hook_event_name") or hook_json.get("event") or "").strip()
        if not event or event == "working":
            low = hk.lower()
            if "userpromptsubmit" in low or "start" in low:
                event = "thinking"
            elif "pretooluse" in low:
                event = "working"
            elif "posttooluse" in low:
                event = "working"
            elif "notification" in low or "permission" in low:
                event = "waiting"
            elif "stop" in low or "sessionend" in low:
                event = "done"
        if not detail:
            tn = hook_json.get("tool_name") or ""
            detail = _tool_label(tn) if tn else (hook_json.get("message") or hook_json.get("detail") or "")
        session = session or str(hook_json.get("session_id") or hook_json.get("session") or "")
        cwd = cwd or str(hook_json.get("cwd") or "")
        if hook_json.get("name"):
            name = str(hook_json.get("name"))

    ev = (event or "working").strip().lower()
    src = (source or "custom").strip() or "custom"
    app_name = (name or src or "Agente").strip()[:32]
    sid = (session or "default").strip()[:64]
    aid = f"ext:{src}:{app_name}:{sid}"
    now = time.time()
    icon_exe = "" if ev == "end" else (_exe(app_name + ".exe") or "")

    with _AGENT_LOCK:
        if ev == "end":
            _CUSTOM_AGENTS.pop(aid, None)
            return None
        prev = _CUSTOM_AGENTS.get(aid) or {}
        if ev == "start":
            st = detail or "Iniciando…"
            done, waiting, err = False, False, False
        elif ev == "thinking":
            st = detail or "Pensando…"
            done, waiting, err = False, False, False
        elif ev == "waiting":
            st = detail or "Esperando respuesta"
            done, waiting, err = False, True, False
        elif ev == "done":
            st = detail or "Listo"
            done, waiting, err = True, False, False
        elif ev == "error":
            st = detail or "Error"
            done, waiting, err = True, False, True
        else:
            st = detail or "Trabajando…"
            done, waiting, err = False, False, False

        title = Path(cwd).name if cwd else (sid if sid != "default" else app_name)
        item = {
            "id": aid,
            "kind": "agent",
            "source": src,
            "app": app_name,
            "icon": icon_exe,
            "title": title,
            "status": st[:90],
            "cwd": cwd,
            "since": prev.get("since") or now,
            "updated": now,
            "done": done,
            "waiting": waiting,
            "error": err,
        }
        _CUSTOM_AGENTS[aid] = item
        return dict(item)


def pop_done_exports():
    with _EXPORT_LOCK:
        out = list(_PENDING_EXPORTS)
        _PENDING_EXPORTS.clear()
        return out


def scan_exports(dirs_cfg=""):
    """Detecta archivos modificándose activamente en carpetas de exportación/render."""
    raw = dirs_cfg if isinstance(dirs_cfg, list) else [x.strip() for x in str(dirs_cfg or "").split(";") if x.strip()]
    now = time.time()
    acts = []
    finished = []
    seen = set()
    with _EXPORT_LOCK:
        for folder in raw[:8]:
            p = Path(os.path.expanduser(folder))
            if not p.is_dir():
                continue
            try:
                for f in p.iterdir():
                    if not f.is_file():
                        continue
                    if f.suffix.lower() not in RENDER_EXTS and not f.name.endswith(".tmp"):
                        continue
                    st = f.stat()
                    key = str(f)
                    seen.add(key)
                    prev = _EXPORT_TRACK.get(key)
                    if now - st.st_mtime < 4.5:
                        growing = prev and (st.st_size != prev["size"] or st.st_mtime != prev["mtime"])
                        _EXPORT_TRACK[key] = {"size": st.st_size, "mtime": st.st_mtime, "done_notified": False}
                        if growing or (now - st.st_ctime < 4.5):
                            acts.append({
                                "id": "exp:" + f.name,
                                "kind": "export",
                                "app": "Exportación",
                                "icon": "",
                                "title": f.name,
                                "status": f"{st.st_size / 1048576:.1f} MB renderizando…",
                                "since": st.st_ctime,
                                "done": False,
                            })
                    elif prev and not prev.get("done_notified") and 5.0 <= (now - st.st_mtime) <= 30:
                        prev["done_notified"] = True
                        finished.append(f.name)
                        _PENDING_EXPORTS.append(f.name)
            except OSError:
                pass
        for k in list(_EXPORT_TRACK):
            if k not in seen and now - _EXPORT_TRACK[k]["mtime"] > 120:
                _EXPORT_TRACK.pop(k, None)
    return acts, finished


def scan(export_dirs=""):
    now = time.time()
    out = []
    # Agentes externos por HTTP (/agent)
    with _AGENT_LOCK:
        for aid, item in list(_CUSTOM_AGENTS.items()):
            age = now - item.get("updated", now)
            if (item.get("done") and age > 20) or age > 300:
                _CUSTOM_AGENTS.pop(aid, None)
                continue
            out.append(dict(item))
    # Orca (transcript local en vivo + detección si orca.exe sigue abierto tras reiniciar Nega)
    orca_exe = _exe("orca.exe")
    orca_added = 0
    latest_orca = None  # (mt, sess, log_p)
    for base in ORCA_DIRS:
        if not base.exists():
            continue
        for sess in base.iterdir():
            if not sess.is_dir():
                continue
            log_p = sess / ".system_generated" / "logs" / "transcript.jsonl"
            try:
                mt = log_p.stat().st_mtime
            except OSError:
                continue
            if latest_orca is None or mt > latest_orca[0]:
                latest_orca = (mt, sess, log_p)
            if now - mt > 180:
                continue
            status, title, started, waiting, done = _orca_session(log_p)
            if not status or (done and not orca_exe and now - mt > 90):
                continue
            orca_added += 1
            out.append({
                "id": "orca:" + sess.name[:12],
                "kind": "agent",
                "app": "Orca",
                "icon": orca_exe,
                "title": title,
                "status": status,
                "since": started or mt,
                "done": done,
                "waiting": waiting,
            })
    if orca_exe and not orca_added:
        if latest_orca and now - latest_orca[0] < 86400:
            mt, sess, log_p = latest_orca
            status, title, started, waiting, done = _orca_session(log_p)
            out.append({
                "id": "orca:" + sess.name[:12],
                "kind": "agent",
                "app": "Orca",
                "icon": orca_exe,
                "title": title or "Sesión activa",
                "status": "En espera" if (now - mt > 180) else (status or "En espera"),
                "since": started or mt,
                "done": True if (now - mt > 180) else bool(done),
                "waiting": False if (now - mt > 180) else bool(waiting),
            })
        else:
            out.append({
                "id": "orca:open",
                "kind": "agent",
                "app": "Orca",
                "icon": orca_exe,
                "title": "Orca",
                "status": "Abierto · En espera",
                "since": now,
                "done": True,
                "waiting": False,
            })
    # Claude Code
    if CLAUDE.exists():
        claude_exe = _exe("claude.exe")
        for proj in CLAUDE.iterdir():
            if not proj.is_dir():
                continue
            for f in proj.glob("*.jsonl"):
                try:
                    mt = f.stat().st_mtime
                except OSError:
                    continue
                if now - mt > 45:
                    continue
                status, cwd, started = _claude_session(f)
                if not status or (status == "Listo" and now - mt > 15):
                    continue
                name = Path(cwd).name if cwd else proj.name.split("-")[-1]
                out.append({"id": "claude:" + f.stem, "kind": "agent", "app": "Claude", "icon": claude_exe,
                            "title": name, "status": status, "since": started or mt, "done": status == "Listo"})
    # Codex (solo carpetas de hoy y ayer + lectura de estado real)
    if CODEX.exists():
        recent = []
        for off in (0, 86400):
            dt = time.localtime(now - off)
            day_dir = CODEX / f"{dt.tm_year:04d}" / f"{dt.tm_mon:02d}" / f"{dt.tm_mday:02d}"
            if day_dir.is_dir():
                try:
                    for p in day_dir.glob("*.jsonl"):
                        try:
                            if now - p.stat().st_mtime < 45:
                                recent.append(p)
                        except OSError:
                            pass
                except OSError:
                    pass
        codex_exe = _exe("codex.exe")
        for p in recent[:3]:
            st_txt, is_done = "Trabajando…", False
            for raw in reversed(_tail_lines(p, size=32000)):
                try:
                    ev = json.loads(raw)
                except Exception:
                    continue
                et = str(ev.get("type") or "")
                pl = ev.get("payload") or {}
                if et == "event_msg" and isinstance(pl, dict):
                    pt = pl.get("type")
                    if pt in ("task_complete", "turn_aborted"):
                        st_txt, is_done = "Listo", True
                        break
                    elif pt in ("agent_reasoning", "task_started"):
                        st_txt, is_done = "Pensando…", False
                        break
                elif et == "response_item" and isinstance(pl, dict):
                    if pl.get("type") == "function_call":
                        st_txt, is_done = _tool_label(pl.get("name", "")), False
                        break
            if is_done and now - p.stat().st_mtime > 15:
                continue
            out.append({"id": "codex:" + p.stem, "kind": "agent", "app": "Codex", "icon": codex_exe,
                        "title": "Codex", "status": st_txt, "since": p.stat().st_ctime, "done": is_done})
    # Descargas en curso
    if DOWNLOADS.exists():
        try:
            for p in DOWNLOADS.iterdir():
                if p.suffix.lower() in PARTIAL:
                    st = p.stat()
                    if now - st.st_mtime < 15:
                        nm = p.name[: -len(p.suffix)]
                        out.append({"id": "dl:" + p.name, "kind": "download", "app": "Descarga", "icon": "",
                                    "title": nm, "status": f"{st.st_size / 1048576:.1f} MB descargados",
                                    "since": st.st_ctime, "done": False})
        except OSError:
            pass
    # Exportaciones activas
    if export_dirs:
        exp_acts, _ = scan_exports(export_dirs)
        out.extend(exp_acts)
    out.sort(key=lambda a: (a.get("done", False), not a.get("waiting", False), -a.get("since", 0)))
    return out[:10]


_CONNECTORS = {
    "claude": {"name": "Claude Code", "path": HOME / ".claude" / "settings.json"},
    "codex": {"name": "Codex", "path": HOME / ".codex" / "hooks.json"},
    "antigravity": {"name": "Antigravity", "path": HOME / ".gemini" / "config" / "hooks.json"},
    "hermes": {"name": "Hermes", "path": HOME / "AppData" / "Local" / "hermes" / "config.yaml"},
}


def _has_nega_hook(path):
    try:
        txt = path.read_text(encoding="utf-8", errors="ignore")
        return "/agent?source=" in txt
    except Exception:
        return False


def agent_connectors_status():
    res = []
    for cid, meta in _CONNECTORS.items():
        p = meta["path"]
        installed = p.parent.exists() or p.exists()
        connected = _has_nega_hook(p) if p.exists() else False
        res.append({
            "id": cid,
            "name": meta["name"],
            "installed": installed,
            "connected": connected,
            "path": str(p),
        })
    return res


def toggle_agent_hook(cid, enable, port=8765):
    meta = _CONNECTORS.get(cid)
    if not meta:
        return {"ok": False, "error": "Conector desconocido"}
    p = meta["path"]
    if cid == "hermes":
        return {"ok": False, "error": "Hermes usa el endpoint HTTP /agent?source=hermes"}
    try:
        p.parent.mkdir(parents=True, exist_ok=True)
        data = {}
        if p.exists():
            raw = p.read_text(encoding="utf-8", errors="ignore")
            bak = p.with_suffix(p.suffix + ".nega-backup")
            if not bak.exists() and raw.strip():
                bak.write_text(raw, encoding="utf-8")
            if raw.strip():
                data = json.loads(raw)
        hooks = data.setdefault("hooks", {})
        cmd = f'curl.exe -s -m 2 --data-binary "@-" "http://127.0.0.1:{int(port)}/agent?source={cid}&name={meta["name"].replace(" ", "%20")}"'
        events = ("UserPromptSubmit", "PreToolUse", "Notification", "Stop")
        for ev in events:
            lst = [x for x in (hooks.get(ev) or []) if "/agent?source=" not in json.dumps(x)]
            if enable:
                lst.append({"hooks": [{"type": "command", "command": cmd}]})
            if lst:
                hooks[ev] = lst
            else:
                hooks.pop(ev, None)
        if not hooks:
            data.pop("hooks", None)
        p.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding="utf-8")
        return {"ok": True, "connectors": agent_connectors_status()}
    except Exception as e:
        return {"ok": False, "error": str(e)}
