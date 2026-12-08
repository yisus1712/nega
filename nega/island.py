"""La isla: una píldora arriba en el centro de la pantalla. Se abre al pasar el ratón."""
import base64
import time
try:
    import tkinter as tk
except Exception:      # runtime sin Tcl/Tk (versión portable): la isla clásica no está
    tk = None
import webbrowser

import segno

from . import audio, media, system

KEY = "#010203"          # color transparente
BG = "#121417"
FG = "#f2f4f5"
MUTED = "#9aa3ab"
ACCENT = "#3ddc97"
RED = "#ff6b6b"


class Island:
    # tkinter es opcional: con Electron (lo normal) esta isla ni se usa.

    def __init__(self, server, panel_url):
        self.srv = server
        self.panel_url = panel_url
        self.root = tk.Tk()
        self.root.withdraw()
        self.s = max(1.0, self.root.winfo_fpixels("1i") / 96)
        self.root.overrideredirect(True)
        self.root.attributes("-topmost", True)
        self.root.attributes("-transparentcolor", KEY)
        self.root.configure(bg=KEY)
        self.canvas = tk.Canvas(self.root, bg=KEY, highlightthickness=0, bd=0)
        self.canvas.pack(fill="both", expand=True)
        self.font = ("Segoe UI", 10)
        self.font_b = ("Segoe UI Semibold", 10)
        self.expanded = False
        self.flash = None          # (texto, hasta)
        self.seen_events = server.event_n
        self.qr_win = None
        self.buttons = []
        self.canvas.bind("<Enter>", lambda e: self.set_expanded(True))
        self.canvas.bind("<Leave>", lambda e: self.root.after(350, self._maybe_collapse))
        self.canvas.bind("<Button-1>", self.on_click)
        self.canvas.bind("<Button-3>", self.on_menu)
        self.menu = tk.Menu(self.root, tearoff=0)
        self.menu.add_command(label="Abrir panel", command=self.open_panel)
        self.menu.add_command(label="Vincular un móvil", command=self.show_qr)
        self.menu.add_separator()
        self.menu.add_command(label="Ocultar la isla", command=self.hide)
        self.menu.add_command(label="Salir de Nega", command=self.quit)
        self.visible = server.island_on
        self.draw()
        self.tick()

    # ---------- dibujo ----------
    def px(self, v):
        return int(v * self.s)

    def _round(self, x1, y1, x2, y2, r, **kw):
        pts = [x1 + r, y1, x2 - r, y1, x2, y1, x2, y1 + r, x2, y2 - r, x2, y2,
               x2 - r, y2, x1 + r, y2, x1, y2, x1, y2 - r, x1, y1 + r, x1, y1]
        return self.canvas.create_polygon(pts, smooth=True, **kw)

    def place(self, w, h):
        sw = self.root.winfo_screenwidth()
        pos = self.srv.store.config.get("island_pos", "centro")
        x = {"izquierda": self.px(12), "derecha": sw - w - self.px(12)}.get(pos, (sw - w) // 2)
        geo = f"{w}x{h}+{x}+{self.px(6)}"
        if geo != getattr(self, "_geo", None):
            self._geo = geo
            self.root.geometry(geo)

    def draw(self):
        c, p = self.canvas, self.px
        c.delete("all")
        self.buttons = []
        m = self.srv.state.get("media")
        n = len(self.srv.clients)
        flash = self.flash if self.flash and self.flash[1] > time.time() else None
        if not self.expanded:
            w, h = p(250), p(34)
            self.place(w, h)
            self._round(0, 0, w, h, p(17), fill=BG, outline="")
            au = self.srv.state.get("audio") or {}
            mic_off = au.get("micMuted")
            line = self.srv.state.get("line")
            c.create_oval(p(14), p(13), p(22), p(21),
                          fill=RED if mic_off else (ACCENT if n else "#4a5058"), outline="")
            if flash:
                txt = flash[0]
            elif mic_off:
                txt = "Micrófono silenciado · " + self._clock(time.time() - (au.get("micSince") or time.time()))
            elif line and m and m.get("playing"):
                txt = "♪ " + line
            elif m and m.get("title"):
                txt = ("▶ " if m.get("playing") else "❚❚ ") + m["title"]
            else:
                txt = f"Nega · {n} móvil(es)" if n else "Nega"
            c.create_text(p(32), h // 2, text=self._cut(txt, 30), fill=FG, font=self.font, anchor="w")
            return
        w, h = p(440), p(222)
        self.place(w, h)
        self._round(0, 0, w, h, p(26), fill=BG, outline="")
        y = p(26)
        if m and m.get("title"):
            c.create_text(p(22), y, text=self._cut(m["title"], 44), fill=FG, font=self.font_b, anchor="w")
            c.create_text(p(22), y + p(20), text=self._cut(m.get("artist") or m.get("app", ""), 50),
                          fill=MUTED, font=self.font, anchor="w")
            bx = w - p(150)
            for i, (lbl, act) in enumerate((("⏮", "prev"), ("⏯" if not m.get("playing") else "⏸", "toggle"),
                                            ("⏭", "next"))):
                self._button(bx + i * p(44), y - p(14), p(38), p(32), lbl, lambda a=act: self.media(a), big=True)
        else:
            c.create_text(p(22), y, text="No suena nada", fill=FG, font=self.font_b, anchor="w")
            c.create_text(p(22), y + p(20), text="Pon música o un vídeo y aparecerá aquí",
                          fill=MUTED, font=self.font, anchor="w")
        line = self.srv.state.get("line")
        if line:
            c.create_text(p(22), p(68), text=self._cut("♪ " + line, 58), fill=ACCENT, font=self.font, anchor="w")
        # volumen y micro
        au = self.srv.state.get("audio") or {}
        y = p(88)
        vol = au.get("volume")
        self._button(p(18), y, p(38), p(30), "🔉", lambda: self.volume(-10), big=True)
        bar_x1, bar_x2 = p(64), p(250)
        c.create_rectangle(bar_x1, y + p(13), bar_x2, y + p(17), fill="#2c3138", outline="")
        if vol is not None:
            c.create_rectangle(bar_x1, y + p(13), bar_x1 + (bar_x2 - bar_x1) * vol / 100, y + p(17),
                               fill=MUTED if au.get("muted") else ACCENT, outline="")
            c.create_text(bar_x2 + p(8), y + p(15), text=f"{vol}%" + (" 🔇" if au.get("muted") else ""),
                          fill=MUTED, font=self.font, anchor="w")
            self.buttons.append((bar_x1, y, bar_x2, y + p(30), self._vol_click))
        self._button(p(318), y, p(38), p(30), "🔊", lambda: self.volume(10), big=True)
        mic_off = au.get("micMuted")
        self._button(p(364), y, p(58), p(30), "🎙✕" if mic_off else "🎙", self.mic, big=True,
                     fill="#5a2328" if mic_off else None)
        y = p(130)
        st = self.srv.state.get("stats") or {}
        info = f"CPU {st.get('cpu', 0):.0f}%   RAM {st.get('ram', 0):.0f}%   ·   {n} móvil(es) conectado(s)"
        timers = self.srv.timers
        if timers:
            info += f"   ·   ⏰ {self._clock(timers[0]['at'] - time.time())}"
        c.create_text(p(22), y, text=info, fill=MUTED, font=self.font, anchor="w")
        if flash:
            c.create_text(p(22), y + p(22), text=self._cut(flash[0], 60), fill=ACCENT, font=self.font, anchor="w")
        y = p(172)
        bw = p(124)
        self._button(p(18), y, bw, p(34), "Vincular móvil", self.show_qr)
        self._button(p(18) + bw + p(14), y, bw, p(34), "Abrir panel", self.open_panel)
        self._button(p(18) + 2 * (bw + p(14)), y, bw, p(34), "Recibidos",
                     lambda: system.open_path(self.srv.store.received))

    def _button(self, x, y, w, h, label, cb, big=False, fill=None):
        self._round(x, y, x + w, y + h, self.px(10), fill=fill or "#23272c", outline="")
        self.canvas.create_text(x + w // 2, y + h // 2, text=label, fill=FG,
                                font=("Segoe UI Symbol", 13) if big else self.font)
        self.buttons.append((x, y, x + w, y + h, cb))

    @staticmethod
    def _clock(secs):
        secs = max(0, int(secs))
        h, rem = divmod(secs, 3600)
        return f"{h}:{rem // 60:02d}:{rem % 60:02d}" if h else f"{rem // 60}:{rem % 60:02d}"

    def _vol_click(self):
        x = self.root.winfo_pointerx() - self.root.winfo_rootx()
        pct = (x - self.px(64)) / (self.px(250) - self.px(64)) * 100
        self._audio(audio.set_volume, max(0, min(100, round(pct))))

    def volume(self, delta):
        v = (self.srv.state.get("audio") or {}).get("volume") or 0
        self._audio(audio.set_volume, max(0, min(100, v + delta)))

    def mic(self):
        muted = audio.toggle_mic()
        self.srv.notify("Micrófono silenciado" if muted else "Micrófono activado")
        self.srv.state["audio"] = audio.state()

    def _audio(self, fn, *a):
        fn(*a)
        self.srv.state["audio"] = audio.state()

    @staticmethod
    def _cut(t, n):
        t = str(t)
        return t if len(t) <= n else t[: n - 1] + "…"

    # ---------- eventos ----------
    def set_expanded(self, v):
        if self.expanded != v:
            self.expanded = v
            self.draw()

    def _maybe_collapse(self):
        x, y = self.root.winfo_pointerxy()
        rx, ry = self.root.winfo_rootx(), self.root.winfo_rooty()
        if not (rx <= x <= rx + self.root.winfo_width() and ry <= y <= ry + self.root.winfo_height()):
            self.set_expanded(False)

    def on_click(self, e):
        for x1, y1, x2, y2, cb in self.buttons:
            if x1 <= e.x <= x2 and y1 <= e.y <= y2:
                cb()
                self.root.after(300, self.draw)
                return
        if not self.expanded:
            self.set_expanded(True)

    def on_menu(self, e):
        self.menu.tk_popup(e.x_root, e.y_root)

    def media(self, action):
        self.srv.call(media.command(action))

    def open_panel(self):
        open_panel(self.panel_url)

    def show_qr(self):
        if self.qr_win and self.qr_win.winfo_exists():
            self.qr_win.destroy()
        url = self.srv.pair_url()
        win = tk.Toplevel(self.root)
        win.title("Vincular móvil · Nega")
        win.configure(bg="white")
        win.attributes("-topmost", True)
        uri = segno.make(url, error="m").png_data_uri(scale=self.px(6), border=2)
        img = tk.PhotoImage(data=base64.b64decode(uri.split(",", 1)[1]))
        lbl = tk.Label(win, image=img, bg="white")
        lbl.image = img
        lbl.pack(padx=20, pady=(20, 6))
        guide = ("La primera vez te guía para instalar el certificado."
                 if url.startswith("http://") else
                 "Entra directo por HTTPS. Si Safari avisa, instala el certificado una vez.")
        tk.Label(win, text=f"Escanéalo con la cámara (misma Wi-Fi).\n{guide}",
                 bg="white", font=("Segoe UI", 11), justify="center").pack()
        tk.Label(win, text=f"o abre  {url.split('#')[0]}  y escribe el código",
                 bg="white", fg="#555", font=("Segoe UI", 10)).pack()
        tk.Label(win, text=self.srv.current_code(), bg="white",
                 font=("Consolas", 26, "bold")).pack(pady=(4, 16))
        self.qr_win = win

    def hide(self):
        self.visible = False
        self.srv.island_on = False
        self.srv.store.config["island"] = False
        self.srv.store.save_config()

    def quit(self):
        self.root.quit()

    def tick(self):
        if self.srv.island_on != self.visible:
            self.visible = self.srv.island_on
        if self.visible:
            self.root.deiconify()
            self.root.attributes("-topmost", True)
        else:
            self.root.withdraw()
        if self.srv.event_n != self.seen_events:
            ev = self.srv.events[-1]["text"] if self.srv.events else ""
            self.seen_events = self.srv.event_n
            if ev and not ev.startswith("Conectado"):
                self.flash = (ev, time.time() + 5)
        if self.visible:
            self.draw()
        self.root.after(1000, self.tick)

    def run(self):
        self.root.mainloop()


def open_panel(url):
    import shutil
    import subprocess
    for exe in ("msedge", "chrome"):
        path = shutil.which(exe)
        if path:
            subprocess.Popen([path, f"--app={url}", "--window-size=1100,800"])
            return
    for p in (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
              r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"):
        try:
            subprocess.Popen([p, f"--app={url}", "--window-size=1100,800"])
            return
        except OSError:
            continue
    webbrowser.open(url)
