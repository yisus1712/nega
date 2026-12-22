"""Arranca Nega: servidor local + isla. Uso: python -m nega [--sin-isla] [--sin-panel]"""
import argparse
import asyncio
import ctypes
import os
import socket
import subprocess
import sys
import threading
import time

try:  # coordenadas en píxeles reales, también con escalado 125 %, 150 %...
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def _electron_bin(root):
    """Devuelve el ejecutable de la isla. Se usa un enlace duro llamado Nega.exe para que en el
    Administrador de tareas los procesos de la isla salgan como Nega.exe y no como electron.exe
    (es el mismo archivo: no ocupa más disco)."""
    dist = root / "isla" / "node_modules" / "electron" / "dist"
    exe = dist / "electron.exe"
    alias = dist / "Nega.exe"
    try:
        if exe.is_file():
            # sin la descripción que trae electron.exe («Electron»), el Administrador de
            # tareas usa el nombre del archivo: Nega.exe
            try:
                from . import winres
                ico = alias.parents[4] / "nega.ico"
            except Exception:
                winres, ico = None, None
            # Copia ya preparada y más nueva que electron.exe: no se toca.
            # Cambiarle el icono separa Nega.exe de electron.exe (Windows reescribe el archivo),
            # así que recrear el enlace en cada arranque obligaba a reescribir 250 MB en frío:
            # eso eran los 30 s de antes de la isla.
            try:
                if (winres and ico and ico.is_file() and alias.is_file()
                        and alias.stat().st_mtime_ns >= exe.stat().st_mtime_ns
                        and winres.listo(alias, ico)):
                    _boot_log("exe isla listo (ya estaba)")
                    return alias
            except Exception:
                pass
            # Enlace duro para que la isla salga como Nega.exe y no como electron.exe.
            mismo = False
            try:
                mismo = alias.exists() and os.path.samefile(alias, exe)
            except Exception:
                mismo = False
            if not mismo:
                if alias.exists():
                    alias.unlink()
                os.link(exe, alias)
            _boot_log("exe isla: enlace")
            try:
                # listo() mira una firma pequeña: no abre el exe de 200 MB en cada arranque.
                if winres and ico and ico.is_file() and not winres.listo(alias, ico) and winres.necesita(alias, ico):
                    winres.preparar(alias, ico)
                    _boot_log("exe isla: recursos")
            except Exception:
                pass
            return alias
    except Exception:
        pass
    if exe.is_file():
        return exe
    return alias


def _spawn_island(exe, root, port, cfg, args, island_on=None):
    """Abre la isla (Electron) con las opciones de la configuración. Devuelve el proceso."""
    cfg = cfg or {}
    mode = cfg.get("dock_autohide_mode")
    if mode not in ("max", "always", "off"):
        mode = "max" if cfg.get("dock_autohide", True) else "off"
    on = bool(cfg.get("island", True)) if island_on is None else bool(island_on)
    if getattr(args, "sin_isla", False):
        on = False
    extra = [
        f"--island={'1' if on else '0'}",
        f"--island-pos={cfg.get('island_pos', 'centro')}",
        f"--island-mon={cfg.get('island_monitor', 'primary')}",
        f"--side-pct={int(cfg.get('side_height_pct', 50))}",
        f"--dock={'1' if cfg.get('dock') else '0'}",
        f"--dock-all={'1' if cfg.get('dock_all_screens', True) else '0'}",
        f"--dock-pos={cfg.get('dock_pos', 'abajo')}",
        f"--dock-below={'1' if cfg.get('dock_below') else '0'}",
        f"--dock-auto={'1' if mode != 'off' else '0'}",
    ]
    if cfg.get("island_cpu"):
        extra.append("--cpu")
    # Menú de Inicio nativo en Rust (≈4 MB frente a 100-145 MB del de Electron). Si el núcleo no
    # está compilado o se apaga con menu_rust=false, Electron sigue usando el menú HTML.
    if cfg.get("menu_rust", True):
        try:
            from . import nucleo
            exe_menu = nucleo.ruta_exe()
        except Exception:
            exe_menu = None
        if exe_menu is not None:
            extra.append(f"--menu-rust={exe_menu}")
            # isla compacta en Rust (en pruebas): la abierta sigue siendo la de Electron
            if cfg.get("island_rust", False) or os.environ.get("NEGA_ISLA_RUST") == "1":
                extra.append("--isla-rust")
            # barra de tareas en Rust (solo abajo; en los lados sigue la de Electron)
            if cfg.get("dock_rust", False) or os.environ.get("NEGA_DOCK_RUST") == "1":
                extra.append("--dock-rust")
    if getattr(args, "abrir_ajustes", False):
        extra.append("--open-settings")
        args.abrir_ajustes = False
    _boot_log("isla: abriendo")
    p = subprocess.Popen([str(exe), str(root / "isla"), f"--port={port}", f"--ppid={os.getpid()}", *extra],
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    _boot_log("isla lanzada")
    return p


HIGH_PRIORITY_CLASS = 0x00000080


def _self_high():
    """Prioridad alta del propio proceso con la API de Windows (psutil abre el proceso desde
    fuera y en algunos casos el cambio no llega a aplicarse de verdad)."""
    try:
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        k32.GetCurrentProcess.restype = ctypes.c_void_p
        k32.SetPriorityClass(ctypes.c_void_p(k32.GetCurrentProcess()), HIGH_PRIORITY_CLASS)
        return True
    except Exception:
        return False


def _keep_high_priority():
    """Reafirma la prioridad del proceso principal tras el arranque: Windows puede devolverla a
    Normal mientras la app está en la fase de inicio de sesión."""
    def run():
        if not _self_high():
            return
        t0 = time.time()
        for d in (0.6, 1.5, 3, 6, 10, 15, 22, 30):
            time.sleep(max(0.0, d - (time.time() - t0)))
            _self_high()
        while True:
            time.sleep(60)
            if not _self_high():
                return

    threading.Thread(target=run, daemon=True, name="nega-prio-self").start()


def _boost_priority(pid):
    """Pone la isla (y sus procesos hijos) en prioridad alta sin bloquear el arranque."""
    def run():
        try:
            import psutil
            psutil.Process(pid).nice(psutil.HIGH_PRIORITY_CLASS)
        except Exception:
            return
        for _ in range(25):   # la isla crea sus procesos durante los primeros segundos
            time.sleep(0.4)
            try:
                for ch in psutil.Process(pid).children(recursive=True):
                    try:
                        ch.nice(psutil.HIGH_PRIORITY_CLASS)
                    except Exception:
                        pass
            except Exception:
                return

    threading.Thread(target=run, daemon=True, name="nega-prio").start()


def _port_busy(port):
    with socket.socket() as s:
        s.settimeout(0.3)
        return s.connect_ex(("127.0.0.1", port)) == 0


def _kill_orphan_islands(force=False):
    """Cierra islas de Nega (Electron) cuyo Nega ya no existe; con force, cualquier isla de Nega."""
    try:
        import psutil
    except Exception:
        return
    me = os.getpid()
    for p in psutil.process_iter(["name", "ppid"]):
        try:
            if (p.info["name"] or "").lower() not in ("electron.exe", "nega.exe"):
                continue
            cmd = " ".join(p.cmdline() or [])
            if "--port=" not in cmd or "isla" not in cmd.lower() or "--type=" in cmd:
                continue
            # Un hijo directo de este Nega es una isla buena; huérfana es la que perdió su Nega.
            # Antes se mataba la isla recién lanzada y había que relanzarla: 5-7 s de arranque.
            parent_ok = bool(p.info["ppid"]) and psutil.pid_exists(p.info["ppid"])
            if force or not parent_ok:
                p.kill()
        except Exception:
            continue


_BOOT_T0 = time.time()


def _boot_log(phase):
    """Apunta cuánto tarda cada fase del arranque (datos/arranque.log, últimas ~200 líneas).
    Sirve para ver dónde se va el tiempo al encender Windows."""
    try:
        from .paths import DATA_DIR
        d = DATA_DIR
        f = d / "arranque.log"
        try:
            import psutil
            created = psutil.Process().create_time()
        except Exception:
            created = _BOOT_T0
        try:
            up = time.time() - psutil.boot_time()
        except Exception:
            up = -1
        line = f"{time.strftime('%Y-%m-%d %H:%M:%S')}" + chr(9) + f"{phase}" + chr(9) + f"+{time.time() - created:.1f}s desde el proceso" + chr(9) + f"{up:.0f}s desde que encendió Windows" + chr(10)
        old = f.read_text(encoding="utf-8").splitlines(True)[-200:] if f.exists() else []
        d.mkdir(parents=True, exist_ok=True)
        f.write_text("".join(old) + line, encoding="utf-8")
    except Exception:
        pass


def main():
    ap = argparse.ArgumentParser(prog="nega")
    ap.add_argument("--sin-isla", action="store_true", help="no mostrar la isla")
    ap.add_argument("--sin-panel", action="store_true", help="no abrir el panel al arrancar")
    ap.add_argument("--abrir-ajustes", action="store_true", help="abrir la ventana de ajustes al arrancar")
    ap.add_argument("--puerto", type=int, help="puerto (por defecto 8765)")
    ap.add_argument("--isla-clasica", action="store_true", help="usar la isla sencilla (sin Electron)")
    ap.add_argument("--tile", nargs=3, metavar=("ID", "TITULO", "VALOR"), help="mostrar un estado vivo en Nega")
    ap.add_argument("--tile-state", default="ok", help="estado del tile: ok|warn|err|clear")
    ap.add_argument("--shelf", nargs="+", metavar="ARCHIVO", help="copiar archivo(s) al Estante de Nega")
    args = ap.parse_args()

    # prioridad alta desde el primer instante: al entrar a Windows compite con todo el login
    _self_high()
    _keep_high_priority()

    _boot_log("inicio")
    from pathlib import Path
    root = Path(__file__).resolve().parent.parent

    # Opciones para abrir la isla sin cargar el servidor (importar aiohttp y todo lo demás
    # cuesta 2-4 s al encender Windows). La isla reintenta la carga hasta que el puerto responde.
    try:
        from .store import Store as _BootStore
        _boot_cfg = _BootStore().config or {}
    except Exception:
        _boot_cfg = {}
    _boot_log("ajustes leídos")
    try:
        _port_boot = int(args.puerto or _boot_cfg.get("port") or 8765)
    except Exception:
        _port_boot = 8765

    # Evitar dos instancias arrancando a la vez (mutex de sesión en Windows)
    _k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _mtx = _k32.CreateMutexW(None, False, "Local\\NegaAppMutex")
    _mtx_err = ctypes.get_last_error()

    if _mtx_err == 183 or _port_busy(_port_boot):  # ERROR_ALREADY_EXISTS
        import json as _json
        import urllib.request as _req
        if args.tile:
            payload = _json.dumps({"id": args.tile[0], "title": args.tile[1], "value": args.tile[2], "state": args.tile_state}).encode()
            r = _req.Request(f"http://127.0.0.1:{_port_boot}/tile", data=payload, headers={"Content-Type": "application/json"})
            _req.urlopen(r, timeout=2).read()
            return
        if args.shelf:
            import os as _os
            paths = [_os.path.abspath(p) for p in args.shelf]
            payload = _json.dumps({"a": "shelfadd", "paths": paths}).encode()
            r = _req.Request(f"http://127.0.0.1:{_port_boot}/api/local/action", data=payload, headers={"Content-Type": "application/json"})
            _req.urlopen(r, timeout=3).read()
            return
        print("Nega ya está abierto.")
        return

    _boot_log("mutex listo")

    # Abrir la isla AQUÍ: es lo último que se ve al entrar a Windows y lo primero que hay que
    # tener listo. Antes se abría después de cargar el servidor y de registrar los atajos.
    _isla_proc = None
    _exe_boot = None
    if not args.isla_clasica:
        _exe_boot = _electron_bin(root)
        _boot_log("exe isla listo")
        if _exe_boot.exists():
            try:
                _isla_proc = _spawn_island(_exe_boot, root, _port_boot, _boot_cfg, args)
            except Exception:
                _isla_proc = None

    from .server import Server
    _boot_log("modulos cargados")

    try:
        _d = int(os.environ.get("NEGA_STARTUP_DELAY_MS", "0") or "0")
    except Exception:
        _d = 0
    if _d > 0:
        time.sleep(_d / 1000.0)
    srv = Server()
    if args.puerto:
        srv.port = args.puerto
    panel_url = f"http://127.0.0.1:{srv.port}/panel"

    ready = threading.Event()
    err = []

    def run():
        loop = asyncio.SelectorEventLoop() if os.name == "nt" else asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
        try:
            loop.run_until_complete(srv.start())
        except Exception as e:
            err.append(e)
            ready.set()
            return
        _boot_log("servidor listo")
        ready.set()
        loop.run_forever()

    threading.Thread(target=run, daemon=True, name="server").start()

    # (la ruta ya se calculó al abrir la isla; no se vuelve a tocar el enlace con la isla abierta)
    electron = _exe_boot if (_exe_boot is not None and _exe_boot.exists()) else _electron_bin(root)
    procs = []

    def launch():
        p = _spawn_island(electron, root, srv.port, srv.store.config, args, island_on=srv.island_on)
        procs.append(p)
        _boost_priority(p.pid)
        return p

    if args.sin_isla:
        srv.island_on = False

    first_proc = _isla_proc
    if first_proc is not None:
        procs.append(first_proc)
        _boost_priority(first_proc.pid)

    def _launch_electron_when_ready():
        nonlocal first_proc
        ready.wait(15)
        if err:
            return
        if electron.exists() and not args.isla_clasica:
            try:
                first_proc = launch()
            except Exception:
                first_proc = None

    if electron.exists() and not args.isla_clasica:
        if first_proc is None:
            # La apertura temprana falló: se intenta otra vez en cuanto el servidor responda.
            try:
                first_proc = launch()
            except Exception:
                first_proc = None
            if first_proc is None:
                threading.Thread(target=_launch_electron_when_ready, daemon=True, name="electron-launch").start()

        def _later_kill_orphans():
            # Quitar islas viejas de otra sesión, ya con la nueva abierta: la búsqueda recorre
            # todos los procesos y al encender Windows tarda varios segundos.
            time.sleep(3)
            _kill_orphan_islands()

        threading.Thread(target=_later_kill_orphans, daemon=True, name="kill-orphans").start()

    ready.wait(10)
    if err:
        print("No pude arrancar el servidor:", err[0])
        sys.exit(1)

    print(f"Nega {srv.port} listo.")
    for ip in srv.ips:
        print(f"  Móvil:  http://{ip}:{srv.port}   (código {srv.current_code()})")
    print(f"  Panel:  {panel_url}")
    print("Cierra esta ventana o usa 'Salir de Nega' (clic derecho en la isla) para terminar.")

    # El panel (/panel) ya no se abre solo al arrancar: las isla y el dock son
    # suficientes. Se abre desde la isla, el menú del icono de la bandeja o el
    # navegador cuando el usuario lo pide (--abrir-ajustes sigue abriendo ajustes).

    # (Electron ya se lanzó arriba; aquí no se relanza.)

    from . import audio, hotkeys, media, obs, system
    hk = srv.store.config.get("hotkeys") or {}

    def mic():
        muted = audio.toggle_mic()
        srv.notify("Micrófono silenciado" if muted else "Micrófono activado")
        srv.state["audio"] = audio.state()

    def island_toggle():
        srv.island_on = not srv.island_on

    def audio_next():
        nxt = audio.cycle_output()
        srv.state["audio"] = audio.state()
        if nxt:
            srv.notify(f"Salida: {nxt['name'][:36]}")

    def open_island_tab(tab="widgets"):
        srv.island_on = True
        srv.state["openTab"] = {"tab": tab, "seq": time.time()}

    def power_cycle_hk():
        pm = system.cycle_power_mode()
        srv.state.setdefault("controls", {})["powerMode"] = pm
        srv.notify(f"Energía: {pm}")

    def color_pick_hk():
        from . import clip
        c = system.color_under_cursor()
        if c:
            clip.set_text(c["hex"])
            srv.notify(f"Color copiado: {c['hex']} ({c['rgb']})")

    def screenshot_shelf_hk():
        res = system.screenshot_to_shelf(str(srv.store.shelf))
        if res:
            srv.notify(f"Captura en Estante: {res['name']}")

    def obs_cmd_hk(cmd):
        cfg = srv.store.config
        srv.call(obs.command(cmd, "", cfg.get("obs_url", ""), cfg.get("obs_pw", "")))

    def launcher_slot_hk(idx):
        slots = srv.store.config.get("launcher_slots") or []
        if 0 <= idx < len(slots):
            path = (slots[idx].get("path") or "").strip()
            if path:
                try:
                    if path.startswith(("http://", "https://")):
                        system.open_url(path)
                    else:
                        os.startfile(os.path.expandvars(path))
                except Exception:
                    pass

    def win_num_hk(idx):
        from . import taskbar as _tb
        pins = srv.dock_pins()
        wins = _tb.windows()
        groups = []
        used = set()
        for p in pins:
            exe = (p.get("exe") or "").lower()
            bn = Path(exe).name.lower() if exe else ""
            ws = [w for w in wins if (exe and (w.get("exe") or "").lower() == exe) or (bn and Path(w.get("exe") or "").name.lower() == bn)]
            for w in ws:
                used.add(w["hwnd"])
            groups.append({"launch": p.get("path"), "wins": ws})
        by_b = {}
        for w in wins:
            if w["hwnd"] in used:
                continue
            k = Path(w.get("exe") or "").name.lower() or str(w["hwnd"])
            by_b.setdefault(k, []).append(w)
        for ws in by_b.values():
            groups.append({"launch": ws[0].get("exe"), "wins": ws})
        if 0 <= idx < len(groups):
            it = groups[idx]
            if it["wins"]:
                _tb.focus(it["wins"][0]["hwnd"])
            elif it["launch"]:
                try:
                    os.startfile(it["launch"])
                except Exception:
                    pass

    def _build_and_start_hotkeys():
        hk_now = srv.store.config.get("hotkeys", {})
        binds = {}
        for name, cb in (
            ("mic", mic),
            ("play", lambda: srv.call(media.command("toggle", None, srv.store.config.get("media_filter", "any"), srv.store.config.get("media_apps", "")))),
            ("island", island_toggle),
            ("audio_next", audio_next),
            ("open_island", lambda: open_island_tab("last")),
            ("timer_toggle", lambda: open_island_tab("widgets")),
            ("new_reminder", lambda: open_island_tab("widgets")),
            ("obs_rec", lambda: obs_cmd_hk("rec_toggle")),
            ("obs_stream", lambda: obs_cmd_hk("stream_toggle")),
            ("power_cycle", power_cycle_hk),
            ("color_pick", color_pick_hk),
            ("screenshot_shelf", screenshot_shelf_hk),
        ):
            if hk_now.get(name):
                binds[hk_now[name]] = cb
        for li in range(6):
            k = hk_now.get(f"launcher_{li + 1}")
            if k:
                binds[k] = (lambda i=li: launcher_slot_hk(i))
        hotkeys.start(binds, on_error=srv.notify)
        print("  Atajos: " + ", ".join(f"{k} = {n}" for n, k in hk_now.items() if k))

    srv.on_hotkeys_reload = _build_and_start_hotkeys
    _build_and_start_hotkeys()

    # Isla nueva (Electron) si está instalada; si no, la isla sencilla de Tk.
    if electron.exists() and not args.isla_clasica:
        def quit_all():
            try:
                srv.restore_taskbar()
            except Exception:
                pass
            for p in procs:
                try:
                    p.terminate()
                    p.wait(timeout=1.5)
                except Exception:
                    try:
                        p.kill()
                    except Exception:
                        pass
            os._exit(0)

        srv.on_quit = quit_all

        def _setup_taskbar_and_watchdog():
            # si Nega se cerró mal con su barra puesta, o la vuelve a poner, o devuelve la de Windows
            try:
                cfg = srv.store.config
                enabled = bool(cfg.get("autostart_enabled", True))
                # Primera vez: si el usuario nunca eligió, el inicio con Windows queda activo.
                # Si Windows lo desactiva después, no se recrea a la fuerza.
                if not cfg.get("autostart_migrated"):
                    if enabled and not srv.autostart_active():
                        srv.set_autostart(True)
                    cfg["autostart_migrated"] = True
                    srv.store.save_config()
                # 1.3.5: una sola vez, el arranque pasa de la tarea programada (o del acceso de
                # la carpeta Inicio) a la clave Run: así «Nega» sale en el Administrador de
                # tareas > Inicio. Solo si el usuario tenía el arranque activado.
                if not cfg.get("autostart_runkey_migrated"):
                    if enabled and (srv.logon_task_active() or srv.STARTUP_LNK.exists()):
                        srv.set_autostart(True)
                    cfg["autostart_runkey_migrated"] = True
                    srv.store.save_config()
                # La tarea de inicio de sesión arranca antes que la clave Run (Windows retrasa
                # las aplicaciones de arranque). Si el instalador no pudo crearla, se crea aquí.
                if enabled and srv.run_key_active() and not srv.logon_task_active():
                    srv._logon_task(True)
            except Exception:
                pass
            try:
                from . import taskbar
                taskbar.start_guard()
                # proceso aparte que devuelve la barra de Windows si Nega muere de golpe
                flags = 0x00000008 | 0x00000200 | 0x01000000  # DETACHED_PROCESS | NEW_PROCESS_GROUP | BREAKAWAY_FROM_JOB
                # el runtime autónomo trae pythonw.exe al lado del intérprete en uso
                _exe_p = Path(sys.executable)
                _pyw = _exe_p.with_name("pythonw.exe")
                _wd_exe = str(_pyw if _pyw.is_file() else _exe_p)
                try:
                    _wd = subprocess.Popen([_wd_exe, "-m", "nega.watchdog", str(os.getpid())],
                                           cwd=str(root), creationflags=flags, close_fds=True)
                except OSError:
                    _wd = subprocess.Popen([_wd_exe, "-m", "nega.watchdog", str(os.getpid())],
                                           cwd=str(root), creationflags=0x00000008 | 0x00000200, close_fds=True)
                _boost_priority(_wd.pid)
                # Esperar a que Electron avise de que la isla y TODOS los Dock tienen datos
                # pintados. Si no llega el aviso, NO se oculta la barra nativa: el usuario
                # conserva el acceso al escritorio.
                # En un PC lento (primer arranque, antivirus analizando) esto puede tardar más de
                # 20 s: mientras tanto la barra de Windows sigue visible y, en cuanto llega el aviso,
                # se oculta. Antes se rendía a los 20 s y dejaba las dos barras a la vez para siempre.
                # No devolver la barra de Windows si se va a ocultar: ese mostrarla y esconderla
                # enseguida es un cambio de área de trabajo más (la barra «sube y baja»).
                cfg0 = srv.store.config
                if not (cfg0.get("dock") or cfg0.get("hide_taskbar_only")):
                    srv.restore_taskbar()
                _hide_taskbar_when_ready()
            except Exception as e:
                print("Barra de tareas:", e)
            # iconos reales de la bandeja para el Dock (proceso aparte; se cierra solo si Nega muere)
            try:
                srv.start_traytap()
            except Exception as e:
                print("Receptor de bandeja:", e)

        def _hide_taskbar_when_ready():
            """Oculta la barra nativa solo cuando la isla y todos los Dock tienen datos pintados."""
            from . import taskbar
            try:
                t_wait = time.monotonic()
                while not srv.windows_ready.wait(1.0):
                    if srv.quit_requested or time.monotonic() - t_wait > 180:
                        return
                if srv.quit_requested:
                    return
                _boot_log("isla y barra pintadas")
                if srv.store.config.get("dock"):
                    cfg = srv.store.config
                    mode = cfg.get("dock_autohide_mode")
                    if mode not in ("max", "always", "off"):
                        mode = "max"
                        cfg["dock_autohide_mode"] = mode
                    cfg["dock_autohide"] = mode in ("max", "always")
                    if not cfg.get("taskbar_hidden_by_nega") or cfg.get("taskbar_autohide_before") is None:
                        cfg["taskbar_autohide_before"] = taskbar.get_autohide()
                        cfg["taskbar_hidden_by_nega"] = True
                    srv.store.save_config()
                    # ocultar primero (esperando a que Explorer esté quieto) y vigilar después:
                    # el vigilante devuelve el área de trabajo cada 1,5 s y aquí se espera quietud.
                    # Si la isla ya la ocultó antes de pintar su barra, no hay que esperar
                    # a que Explorer se quede quieto: ya está hecha.
                    taskbar.hide_windows_taskbar(settle=not taskbar.taskbar_hidden())
                    taskbar.guard_set(True)
                    _boot_log("barra de Windows oculta")
                elif srv.store.config.get("hide_taskbar_only"):
                    cfg = srv.store.config
                    if not cfg.get("taskbar_hidden_by_nega") or cfg.get("taskbar_autohide_before") is None:
                        cfg["taskbar_autohide_before"] = taskbar.get_autohide()
                        cfg["taskbar_hidden_by_nega"] = True
                        srv.store.save_config()
                    taskbar.hide_windows_taskbar(settle=not taskbar.taskbar_hidden())
                    taskbar.guard_set(True)
                    _boot_log("barra de Windows oculta")
                else:
                    srv.restore_taskbar()
            except Exception as e:
                print("Barra de tareas:", e)

        threading.Thread(target=_setup_taskbar_and_watchdog, daemon=True, name="boot-setup").start()
        # Esperar a que el hilo de lanzamiento de Electron termine (máx. 8 s)
        for _ in range(80):
            if first_proc is not None or not (electron.exists() and not args.isla_clasica):
                break
            time.sleep(0.1)
        crashes = 0
        try:
            while True:
                t_start = time.monotonic()
                proc_now = first_proc if first_proc is not None else launch()
                first_proc = None
                code = proc_now.wait()
                if srv.quit_requested:
                    break
                # Que quede apuntado: si la isla se cae, la barra de Windows vuelve hasta que
                # la isla nueva esté lista (se veía como «parpadeo» o las dos barras a la vez).
                try:
                    from . import taskbar as _tb
                    _tb._log(f"isla_cerrada code={code} vivio={time.monotonic() - t_start:.1f}s")
                except Exception:
                    pass
                # La isla/Dock se cerró sin pedirlo: devolver YA la barra de Windows y no
                # volver a ocultarla hasta que la nueva isla avise de que está lista.
                srv.windows_ready.clear()
                try:
                    srv.restore_taskbar()
                except Exception:
                    pass
                threading.Thread(target=_hide_taskbar_when_ready, daemon=True, name="taskbar-rehide").start()
                if time.monotonic() - t_start > 45:
                    crashes = 0
                if code == 3:
                    # otra isla (huérfana) tenía el sitio: la cerramos y volvemos a intentarlo
                    _kill_orphan_islands(force=True)
                    crashes += 1
                    if crashes < 5:
                        time.sleep(1)
                        continue
                else:
                    crashes += 1
                print("La isla se cerró (código", code, "), la reabro.")
                if crashes >= 3:
                    print("La isla falla; Nega sigue funcionando sin ella.")
                    try:
                        srv.restore_taskbar()
                    except Exception:
                        pass
                    while not srv.quit_requested:
                        time.sleep(1)
                    break
                time.sleep(2)
        except KeyboardInterrupt:
            pass
        quit_all()

    try:
        from .island import Island
        Island(srv, panel_url).run()
    except KeyboardInterrupt:
        pass
    except Exception as e:  # sin Tk: sigue funcionando sin isla
        print("Isla desactivada:", e)
        try:
            while True:
                time.sleep(3600)
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
