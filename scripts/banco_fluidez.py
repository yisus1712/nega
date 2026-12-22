"""Banco de fluidez de la interfaz en Rust: graba la pantalla de verdad y cuenta lo que se ve.

    python scripts/banco_fluidez.py [--exe ruta] [--salida carpeta] [--monitor 0] [--solo abrir,letra]

Arranca un núcleo aparte sobre un fondo liso (la isla de siempre no se toca), repite cada animación
y saca, por escena:
  * fps reales en pantalla y el hueco más largo entre dos fotogramas distintos (vídeo a la
    frecuencia del monitor, con Desktop Duplication);
  * milisegundos de trabajo por fotograma y refrescos perdidos (los apunta el propio núcleo);
  * la curva de ancho y alto de la isla, para ver saltos, y una tira de imágenes.
Necesita ffmpeg con ddagrab y Pillow. No mueve el ratón ni cambia ajustes: el servidor es fingido.
"""
import argparse, ctypes, json, os, subprocess, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.request import urlopen

RAIZ = Path(__file__).resolve().parent.parent
W, H, Y0 = 760, 420, 330           # zona grabada, centrada en el monitor
FONDO = (0, 90, 160)
CANTO = "isla canto Prueba|Nadie|Una frase corta para empezar|Esta frase es bastante mas larga y no cabe entera en la isla cerrada|Otra frase normal|Y la ultima del todo"
# nombre, órdenes [(segundo, orden)], duración, órdenes para dejarlo como estaba
ESCENAS = [
    ("abrir_muesca", [(0.25, "isla abrir")], 1.3, ["isla cerrar"], "muesca"),
    ("cerrar_muesca", [(0.25, "isla cerrar")], 1.2, [], "muesca"),
    ("abrir_linea", [(0.25, "isla abrir")], 1.3, ["isla cerrar"], "slim"),
    ("cerrar_linea", [(0.25, "isla cerrar")], 1.2, [], "slim"),
    ("abrir_flotante", [(0.25, "isla abrir")], 1.3, ["isla cerrar"], "flotante"),
    ("pestanas", [(0.2, "isla abrir notifs"), (0.8, "isla abrir controls"), (1.4, "isla abrir widgets")], 2.1, ["isla cerrar"], "flotante"),
    ("aviso", [(0.25, "isla probar Marta|Llego en cinco minutos|")], 1.4, [], "flotante"),
    ("letra_cerrada", [(0.1, CANTO)], 5.0, [], "flotante"),
    ("letra_abierta", [(0.1, "isla abrir")], 5.0, ["isla cerrar", "isla canto off"], "flotante"),
    # canciones servidas de verdad (carátula, letra y posición), con «!» delante
    ("cambio_cerrada", [(0.3, "isla pasa siguiente"), (0.32, "!2")], 2.4, [], "flotante"),
    ("cambio_siguiente", [(0.3, "isla pasa siguiente"), (0.32, "!2")], 2.4, ["isla cerrar"], "flotante"),
    ("cambio_anterior", [(0.3, "isla pasa anterior"), (0.32, "!1")], 2.4, ["isla cerrar"], "flotante"),
    ("cambio_sin_letra", [(0.3, "isla pasa siguiente"), (0.32, "!3")], 2.6, ["isla cerrar"], "flotante"),
    ("sacudida", [(0.3, "isla sacude")], 1.1, ["isla cerrar"], "flotante"),
    ("cambio_con_letra", [(0.3, "isla pasa anterior"), (0.32, "!2")], 2.6, ["isla cerrar", "!0"], "flotante"),
    # letra palabra a palabra, con coros y una pausa; pasear con la rueda y saltar a una frase
    ("palabras_cerrada", [(0.1, "isla cerrar")], 7.0, [], "flotante"),
    ("palabras_abierta", [], 7.0, ["isla cerrar"], "flotante"),
    ("paseo", [(0.3, "@rueda -120"), (0.6, "@rueda -120"), (0.9, "@rueda -60"), (1.0, "@rueda -60"), (2.2, "@clic 200 130")], 4.5, ["isla cerrar", "!0"], "flotante"),
]
ANTES = {"cambio_cerrada": "!1", "cambio_siguiente": "!1", "cambio_anterior": "!2", "cambio_sin_letra": "!2", "sacudida": "!3", "cambio_con_letra": "!3", "palabras_cerrada": "!4", "palabras_abierta": "!4", "paseo": "!4"}
CANCIONES = {
    "1": ("Marea alta", "Los Faros", (214, 84, 60), 150.0, 95.0, ["Subio la marea y no te vi", "La orilla se quedo sin luz", "Y el faro preguntaba por ti", "Toda la noche"]),
    "2": ("Tren de las seis", "Nora Vidal", (52, 104, 214), 210.0, 2.0, ["Sale un tren a las seis", "Con las ventanas abiertas", "Llevame donde tu estes", "Que aqui ya no queda nadie"]),
    "3": ("Interludio en gris", "Banda sin voz", (70, 160, 96), 120.0, 1.0, []),
    "4": ("Farolas", "Nora Vidal", (150, 60, 170), 90.0, 0.0, ["Se encienden las farolas", "Y yo sigo andando sola por la calle mayor (calle mayor)", "", "Dime que vas a volver (vuelve, vuelve)", "Antes de que salga el sol", "Dimelo otra vez", "Antes del amanecer"]),
}
PALABRAS = {"4"}   # con el momento de cada palabra


def con_palabras(filas, dura=2.8):
    """Reparte cada frase en palabras con un ritmo desigual, como cantaria alguien."""
    v = []
    for t, x in filas:
        ps = x.split(); paso = dura / max(1, len(ps)); v.append([[round(t + 0.15 + n * paso + (0.12 if n % 2 else 0), 3), q] for n, q in enumerate(ps)] or None)
    return v, [t + 3.1 for t, _ in filas]


class Fingido(BaseHTTPRequestHandler):
    real = 8765
    puesto = {"islandMonitor": "", "timers": [], "activities": [], "agents": [], "fgBig": False, "fgWin": False, "fgFull": False,
              "hideInFullscreen": False, "obs": {}, "appRules": [], "autoHide": False, "islandPos": "centro", "reduceMotion": False, "media": {}, "notifIsland": False, "islandOpenScale": 95}

    suena = None; desde = 0.0

    @classmethod
    def pon(cls, k): cls.suena = CANCIONES.get(k) and k; cls.desde = time.time()

    @classmethod
    def musica(cls, d):
        tit, art, _c, dur, pos, frases = CANCIONES[cls.suena]; ahora = time.time()
        d.update({"serverTime": ahora, "liveMusic": True, "lyrics": True, "musicTint": True, "media": {"title": tit, "artist": art, "app": "Spotify", "exe": "", "playing": True,
                  "position": pos + ahora - cls.desde, "posAt": ahora, "duration": dur, "hasArt": True, "artKey": 9000 + int(cls.suena)}})
        # la letra tarda un poco en llegar, como la de verdad
        d["lyricsData"] = {"loading": True} if ahora - cls.desde < 0.5 else {"key": f"{tit}|{art}", "synced": [[pos - 1 + 4 * n, x] for n, x in enumerate(frases)], "plain": "", "none": not frases}
        if cls.suena in PALABRAS and d["lyricsData"].get("synced"): d["lyricsData"]["words"], d["lyricsData"]["ends"] = con_palabras(d["lyricsData"]["synced"])

    def caratula(self, k):
        import io
        from PIL import Image, ImageDraw
        im = Image.new("RGB", (300, 300), CANCIONES[k][2]); g = ImageDraw.Draw(im)
        g.ellipse((60, 60, 240, 240), fill=tuple(min(255, c + 70) for c in CANCIONES[k][2])); g.rectangle((0, 200, 300, 300), fill=tuple(c // 2 for c in CANCIONES[k][2]))
        b = io.BytesIO(); im.save(b, "PNG"); self.responde(200, b.getvalue(), "image/png")

    def log_message(self, *a): pass

    def responde(self, codigo, cuerpo, tipo="application/json"):
        try:
            self.send_response(codigo); self.send_header("Content-Type", tipo); self.send_header("Content-Length", str(len(cuerpo)))
            self.end_headers(); self.wfile.write(cuerpo)
        except OSError: pass

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length") or 0)); self.responde(200, b'{"ok":true}')

    def do_GET(self):
        if self.path.startswith("/api/art?k=900"): return self.caratula(self.path[-1])
        if self.suena and self.path.startswith("/api/lyrics"):
            d = {}; self.musica(d); return self.responde(200, json.dumps(d["lyricsData"]).encode())
        try:
            with urlopen(f"http://127.0.0.1:{self.real}{self.path}", timeout=5) as r: b, tipo = r.read(), r.headers.get("Content-Type", "")
        except Exception: return self.responde(502, b"{}")
        if "/state" in self.path:
            d = json.loads(b); d.update(self.puesto)
            if self.suena: self.musica(d)
            b = json.dumps(d).encode()
        self.responde(200, b, tipo)


def nombre_monitor(x, y):
    from ctypes import wintypes as wt
    class MI(ctypes.Structure): _fields_ = [("n", wt.DWORD), ("a", wt.RECT), ("b", wt.RECT), ("f", wt.DWORD), ("nombre", ctypes.c_wchar * 32)]
    u = ctypes.windll.user32; u.MonitorFromPoint.restype = wt.HMONITOR; u.MonitorFromPoint.argtypes = (wt.POINT, wt.DWORD); u.GetMonitorInfoW.argtypes = (wt.HMONITOR, ctypes.c_void_p)
    m = MI(); m.n = ctypes.sizeof(MI); u.GetMonitorInfoW(u.MonitorFromPoint(wt.POINT(x + 1, y + 1), 2), ctypes.byref(m)); return m.nombre


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--exe", default=str(RAIZ / "nucleo/target/release/nega-nucleo.exe")); a.add_argument("--salida", default=str(RAIZ / "dist/banco"))
    a.add_argument("--solo", default=""); a.add_argument("--monitor", type=int, default=1, help="0 principal, 1 segundo (si no hay, el principal)"); a.add_argument("--hz", type=int, default=0)
    o = a.parse_args(); sal = Path(o.salida); sal.mkdir(parents=True, exist_ok=True)
    u = ctypes.windll.user32; u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    from ctypes import wintypes as wt
    mons = []
    CB = ctypes.WINFUNCTYPE(wt.BOOL, wt.HMONITOR, wt.HDC, ctypes.POINTER(wt.RECT), wt.LPARAM)
    def cada(m, _d, rc, _l):
        dx, dy = ctypes.c_uint(96), ctypes.c_uint(96); ctypes.windll.shcore.GetDpiForMonitor(m, 0, ctypes.byref(dx), ctypes.byref(dy))
        mons.append((rc[0].left, rc[0].top, rc[0].right - rc[0].left, dx.value / 96)); return True
    u.EnumDisplayMonitors(0, None, CB(cada), 0); mons.sort(key=lambda m: (m[0], m[1]) != (0, 0))
    k = min(o.monitor, len(mons) - 1); mx, my, mw, esc = mons[k]
    global W, H, Y0; W, H, Y0 = int(W * esc) // 2 * 2, int(H * esc) // 2 * 2, Y0
    Fingido.puesto["islandMonitor"] = f"disp:{k}"
    if not o.hz:
        # la frecuencia de ESE monitor
        dc = ctypes.windll.gdi32.CreateDCW(None, nombre_monitor(mx, my), None, None); o.hz = ctypes.windll.gdi32.GetDeviceCaps(dc, 116)
    hz = o.hz
    srv = ThreadingHTTPServer(("127.0.0.1", 0), Fingido); threading.Thread(target=srv.serve_forever, daemon=True).start()
    import tkinter as tk
    v = tk.Tk(); v.overrideredirect(True); v.configure(bg="#%02x%02x%02x" % FONDO)
    x0 = (mw - W) // 2; v.geometry(f"{W}x{H}+{mx + x0}+{my + Y0}"); v.attributes("-topmost", True); v.update()
    env = dict(os.environ, NEGA_ISLA_RUST="1", NEGA_ISLA_Y=str(Y0), NEGA_MENU_PRUEBA="1")
    p = subprocess.Popen([str(Path(o.exe).resolve()), "--ui", "--port", str(srv.server_port)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env, creationflags=0x08000000)
    lineas = []
    threading.Thread(target=lambda: [lineas.append(l.decode("utf-8", "replace").strip()) for l in p.stdout], daemon=True).start()
    def raton(que, *v):
        """Rueda y clic por mensajes a la isla de prueba (el ratón de verdad no se mueve). Coordenadas de la isla abierta."""
        hs = []
        @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
        def una(h, _l):
            pid = wt.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(pid)); n = ctypes.create_unicode_buffer(40); u.GetClassNameW(h, n, 40)
            if pid.value == p.pid and n.value == "NegaIsla": hs.append(h)
            return True
        u.EnumWindows(una, 0); u.PostMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
        q = wt.RECT(); u.GetClientRect(hs[0], ctypes.byref(q)); s = Fingido.puesto["islandOpenScale"] / 100 * esc
        if que == "rueda": return u.PostMessageW(hs[0], 0x20A, (int(v[0]) & 0xFFFF) << 16, 0)
        x, y = int(q.right / 2 + (float(v[0]) - 232) * s), int(float(v[1]) * s)
        u.PostMessageW(hs[0], 0x201, 1, y << 16 | x); u.PostMessageW(hs[0], 0x202, 0, y << 16 | x)
    def di(t):
        if t.startswith("!"): return Fingido.pon(t[1:])
        if t.startswith("@"): return raton(*t[1:].split())
        p.stdin.write((t + "\n").encode()); p.stdin.flush()
    def espera(s):
        fin = time.perf_counter() + s
        while (q := fin - time.perf_counter()) > 0: v.update(); time.sleep(min(q, 0.01))
    def debajo():
        """El fondo, justo debajo de la isla de prueba (y las dos por encima de lo demás)."""
        isla = []
        @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
        def una(h, _l):
            pid = wt.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(pid)); q = wt.RECT(); u.GetWindowRect(h, ctypes.byref(q))
            if pid.value == p.pid and u.IsWindowVisible(h) and q.top == my + Y0: isla.append(h)
            return True
        u.EnumWindows(una, 0)
        if isla:
            u.SetWindowPos(isla[0], wt.HWND(-1), 0, 0, 0, 0, 0x13)
            u.SetWindowPos(wt.HWND(u.GetAncestor(v.winfo_id(), 2)), isla[0], 0, 0, 0, 0, 0x13)
        return bool(isla)
    res = []; solo = [s for s in o.solo.split(",") if s]
    try:
        espera(3.5); forma = None
        for nom, ords, dur, luego, f in ESCENAS:
            if solo and nom not in solo: continue
            if f != forma: di(f"isla forma {f}"); forma = f; espera(0.8)
            if nom in ANTES:
                if Fingido.suena != ANTES[nom][1:] or ANTES[nom][1:] in PALABRAS: di("isla canto off"); di(ANTES[nom]); espera(2.6)
                if nom != "cambio_cerrada": di("isla abrir music"); espera(1.2)
            if nom.startswith("cerrar"): di("isla abrir"); espera(1.0)
            if not debajo(): print(f"{nom}: la isla de prueba no está a la vista")
            vid = sal / f"{nom}.nut"
            ff = subprocess.Popen(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-stats", "-f", "lavfi", "-i",
                f"ddagrab=output_idx={k}:framerate={hz}:offset_x={x0}:offset_y={Y0}:video_size={W}x{H}:draw_mouse=0,hwdownload,format=bgra",
                "-t", str(dur + 0.8), "-fps_mode", "passthrough", "-c:v", "libx264rgb", "-preset", "ultrafast", "-qp", "0", str(vid)], stdin=subprocess.DEVNULL, stderr=open(sal / "ffmpeg.log", "ab"), creationflags=0x08000000)
            espera(0.7); n0 = len(lineas); di("medir empezar"); t0 = time.perf_counter()
            for t, orden in ords: espera(t - (time.perf_counter() - t0)); di(orden)
            espera(dur - (time.perf_counter() - t0)); di("medir acabar"); espera(0.2)
            while ff.poll() is None: espera(0.05)
            med = [json.loads(l) for l in lineas[n0:] if l.startswith('{"t":"medida"')]
            res.append((nom, vid, max(med, key=lambda m: len(m["pasos"]), default=None)))
            for t in luego: di(t)
            espera(0.9 if luego else 0.3)
    finally:
        try: di("cerrar"); p.wait(2)
        except Exception: p.kill()
        v.destroy(); srv.shutdown()
    informe(res, sal, hz)


def informe(res, sal, hz):
    from PIL import Image, ImageChops, ImageDraw
    print(f"{'escena':15} {'fps':>5} {'hueco máx':>9} {'p95':>6} | {'trabajo ms med/p95/máx':>24} {'perdidos':>9}   (pantalla a {hz} Hz)")
    todo = {}
    for nom, vid, med in res:
        t = [float(x) for x in subprocess.run(["ffprobe", "-v", "error", "-show_entries", "packet=pts_time", "-of", "csv=p=0", str(vid)], capture_output=True, text=True).stdout.replace(",", " ").split()]
        t.sort()
        crudo = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(vid), "-f", "rawvideo", "-pix_fmt", "rgb24", "-fps_mode", "passthrough", "-"], capture_output=True).stdout
        n = min(len(crudo) // (W * H * 3), len(t)); curva = []; antes = None; ims = []
        liso = Image.new("RGB", (W, H), FONDO)
        for k in range(n):
            im = Image.frombytes("RGB", (W, H), crudo[k * W * H * 3:(k + 1) * W * H * 3])
            if antes is not None and im.tobytes() == antes.tobytes(): continue
            b = ImageChops.difference(im, liso).convert("L").point(lambda q: 255 if q > 24 else 0).getbbox() or (0, 0, 0, 0)
            curva.append((t[k], b[2] - b[0], b[3])); ims.append(im); antes = im
        # solo mientras se mueve: los huecos de más de 120 ms son estar quieto
        d = [(b[0] - a[0]) * 1000 for a, b in zip(curva, curva[1:])]; d = [x for x in d if x < 120]
        s = sorted(d) or [0]; fps = 1000 * len(d) / max(sum(d), 1) if d else 0
        q = lambda z, f: sorted(z)[min(len(z) - 1, int(len(z) * f))] if z else 0
        tr = med["trabajo"] if med else []; pa = [x for x in med["pasos"] if x < 120] if med else []
        per = sum(round(x * hz / 1000) - 1 for x in pa if x * hz / 1000 > 1.5)
        print(f"{nom:15} {fps:5.0f} {s[-1]:9.1f} {q(d, .95):6.1f} | {q(tr, .5):8.2f}{q(tr, .95):8.2f}{max(tr, default=0):8.2f} {per:5}/{len(pa)}")
        todo[nom] = {"fps": round(fps), "hueco_max": round(s[-1], 1), "curva": curva, "trabajo": tr, "pasos": pa}
        if ims:
            # doce momentos repartidos por el movimiento
            mov = [k for k in range(1, len(curva)) if curva[k][1:] != curva[k - 1][1:]] or list(range(len(curva)))
            # el tramo se cuenta desde el primer cambio grande de tamaño
            grande = [k for k in mov if abs(curva[k][1] - curva[mov[0] - 1 if mov[0] else 0][1]) + abs(curva[k][2] - curva[mov[0] - 1 if mov[0] else 0][2]) > 3]
            ini, fin = max((grande or mov)[0] - 1, 0), min(mov[-1] + 1, len(ims) - 1)
            if nom in ANTES:
                # desde que cambia la canción (un cambio grande de imagen), 1,1 s
                gordo = [k for k in range(1, len(ims)) if sum(ImageChops.difference(ims[k], ims[k - 1]).convert("L").point(lambda q: 1 if q > 10 else 0).histogram()[1:2]) > (120 if nom == "sacudida" else 900 if nom == "cambio_cerrada" else 6000)]
                ini = max((gordo or [1])[0] - 1, 0); fin = max([k for k in range(len(ims)) if curva[k][0] <= curva[ini][0] + (0.5 if nom == "sacudida" else 1.1)])
            tira = Image.new("RGB", (4 * 384, 3 * 226), (20, 20, 20)); g = ImageDraw.Draw(tira)
            for k in range(12):
                j = min(range(ini, fin + 1), key=lambda z: abs(curva[z][0] - (curva[ini][0] + (curva[fin][0] - curva[ini][0]) * (k / 11) ** (1.6 if nom != "letra_abierta" and nom not in ANTES else 1))))
                tira.paste(ims[j].resize((380, 210), Image.LANCZOS), (k % 4 * 384, k // 4 * 226 + 14)); g.text((k % 4 * 384 + 4, k // 4 * 226 + 1), f"{(curva[j][0] - curva[ini][0]) * 1000:.0f} ms  {curva[j][1]}x{curva[j][2]}", fill="white")
            tira.save(sal / f"{nom}.png")
    (sal / "medidas.json").write_text(json.dumps(todo), encoding="utf-8")


if __name__ == "__main__":
    main()
