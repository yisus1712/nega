"""Webcam virtual: el móvil manda fotogramas JPEG y el PC los publica como cámara.

El dispositivo que ven Zoom, Teams, Meet u OBS es el de siempre ("OBS Virtual
Camera" o la cámara virtual que haya instalada); aquí solo se alimenta. Un hilo
aparte hace la decodificación y el envío, así que la red nunca bloquea la webcam
y el fotograma más viejo se tira: manda la latencia, no la cola.
"""
import functools
import importlib.util
import io
import os
import threading
import time

try:
    from PIL import Image
except Exception:  # pragma: no cover - Pillow es dependencia base
    Image = None

# numpy y pyvirtualcam se cargan al abrir la cámara, no al arrancar: numpy reserva 32 MB por cada
# hilo de cálculo (más de 350 MB en total) y casi nunca hacen falta. Aquí basta con un hilo.
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
np = pyvirtualcam = None


def _load():
    global np, pyvirtualcam
    if pyvirtualcam is None:
        import numpy
        import pyvirtualcam as pv
        np, pyvirtualcam = numpy, pv

# el móvil puede mandar el vídeo en vertical (720x1280, 1080x1920): el alto no
# puede quedarse en 1080 o la cámara recortaría el encuadre.
MAX_W, MAX_H = 1920, 1920
MAX_FPS = 60
IDLE_KEEP = 40.0          # s repitiendo el último fotograma antes de soltar la cámara
BACKENDS = (None, "obs", "unitycapture")   # None = el que pyvirtualcam encuentre solo


@functools.lru_cache(maxsize=1)
def available():
    """Si están instalados (sin cargarlos todavía)."""
    return bool(Image and importlib.util.find_spec("numpy") and importlib.util.find_spec("pyvirtualcam"))


def _rgb_array(img):
    """Array RGB contiguo que pyvirtualcam pueda leer sin copias extra."""
    arr = np.asarray(img)
    if arr.dtype != np.uint8 or arr.ndim != 3 or arr.shape[2] != 3:
        arr = np.array(img.convert("RGB"), dtype=np.uint8)
    if not arr.flags.c_contiguous or not arr.flags.writeable:
        arr = np.ascontiguousarray(arr)
    return arr


def _fit(img, w, h):
    """Encaja el fotograma en w×h sin deformarlo: mismo aspecto y bandas negras si sobra."""
    iw, ih = img.size
    if not iw or not ih:
        return img.resize((w, h))
    k = min(w / iw, h / ih)
    nw, nh = max(2, round(iw * k)), max(2, round(ih * k))
    if (nw, nh) != (iw, ih):
        img = img.resize((nw, nh), Image.Resampling.BILINEAR)
    if (nw, nh) == (w, h):
        return img
    base = Image.new("RGB", (w, h))
    base.paste(img, ((w - nw) // 2, (h - nh) // 2))
    return base


class CameraBridge:
    def __init__(self):
        self._lock = threading.Lock()
        self._wake = threading.Condition(self._lock)
        self._frame = None            # último JPEG recibido, sin procesar
        self._last = None             # último procesado (se repite si el móvil calla)
        self._preview = None
        self._thread = None
        self._stop = threading.Event()
        self.w, self.h, self.fps = 1280, 720, 30
        self.src_w, self.src_h = 1280, 720
        self.mirror = False
        self.name = ""
        self.active = False
        self.backend = ""
        self.device = ""
        self.error = ""
        self.frames = self.sent = self.dropped = self.bytes_in = 0
        self.started_at = 0.0
        self.last_frame_at = 0.0
        self.decode_ms = 0.0
        self._fails = 0

    # ---------- estado ----------
    def status(self):
        now = time.time()
        with self._lock:
            last, frames, sent, dropped, nbytes = (
                self.last_frame_at, self.frames, self.sent, self.dropped, self.bytes_in)
        span = max(0.5, now - self.started_at) if self.started_at else 0.0
        return {
            "available": available(),
            "active": self.active,
            "device": self.device,
            "backend": self.backend,
            "w": self.w, "h": self.h, "fps": self.fps,
            "srcW": self.src_w, "srcH": self.src_h, "mirror": self.mirror,
            "frames": frames, "sent": sent, "dropped": dropped,
            "kbps": round(nbytes * 8 / 1000 / span) if span else 0,
            "fpsReal": round(sent / span, 1) if span else 0,
            "idle": round(now - last, 1) if last else None,
            "stale": bool(last and now - last > 2.0),
            "decodeMs": round(self.decode_ms, 1),
            "error": self.error,
            "client": self.name,
        }

    def preview(self):
        with self._lock:
            return self._preview

    # ---------- control ----------
    def start(self, w=None, h=None, fps=None, name="", mirror=False, out_h=0):
        if not available():
            raise RuntimeError(
                "Falta la cámara virtual: instala pyvirtualcam y numpy (o OBS Studio)")
        w = max(160, min(MAX_W, int(w or self.w)))
        h = max(120, min(MAX_H, int(h or self.h)))
        fps = max(5, min(MAX_FPS, int(fps or 30)))
        w -= w % 2
        h -= h % 2
        # tamaño de captura -> tamaño de salida (el que ve Zoom, Meet o Teams)
        ow, oh = w, h
        try:
            out_h = int(out_h or 0)
        except (TypeError, ValueError):
            out_h = 0
        if out_h and 120 <= out_h < h:
            oh = out_h - (out_h % 2)
            ow = round(w * oh / h)
            ow -= ow % 2
        ow, oh = max(160, min(MAX_W, ow)), max(120, min(MAX_H, oh))
        # La cámara virtual sale siempre en horizontal y con el mismo tamaño. Zoom, Discord o
        # Teams se quedan con el formato del principio: si al girar el móvil se reabría con otra
        # forma, la imagen salía estirada. El fotograma se encaja sin deformar (con bandas
        # negras si va en vertical).
        if oh > ow:
            ow, oh = oh, ow
        mirror = bool(mirror)
        if self.active and (fps, mirror) == (self.fps, self.mirror):
            self.src_w, self.src_h = w, h
            self.name = str(name or self.name)[:40]
            return self.status()
        self.stop()
        self.src_w, self.src_h = w, h
        self.w, self.h, self.fps, self.mirror = ow, oh, fps, mirror
        self.name = str(name or "")[:40]
        self.error = self.backend = self.device = ""
        self.frames = self.sent = self.dropped = self.bytes_in = 0
        self.decode_ms = 0.0
        with self._lock:
            self._frame = self._last = self._preview = None
        self.last_frame_at = 0.0
        self.started_at = time.time()
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, name="nega-cam", daemon=True)
        self._thread.start()
        for _ in range(60):          # el dispositivo tarda ~50 ms en abrir
            if self.active or self.error:
                break
            time.sleep(0.02)
        if not self.active and self.error:
            raise RuntimeError(self.error)
        return self.status()

    def stop(self):
        self._stop.set()
        with self._wake:
            self._wake.notify_all()
        th = self._thread
        if th and th.is_alive() and th is not threading.current_thread():
            th.join(timeout=2.0)
        self._thread = None
        self.active = False
        with self._lock:
            self._frame = self._last = self._preview = None
        return self.status()

    def push(self, data):
        """Un fotograma JPEG nuevo desde el móvil. Si el anterior seguía sin
        procesarse se descarta: no merece la pena ir con retraso."""
        if not data:
            return False
        with self._wake:
            if self._frame is not None:
                self.dropped += 1
            self._frame = data
            self.last_frame_at = time.time()
            self.frames += 1
            self.bytes_in += len(data)
            self._wake.notify()
        return True

    # ---------- hilo de salida ----------
    def _open(self):
        last = None
        _load()
        for backend in BACKENDS:
            try:
                kw = {"width": self.w, "height": self.h, "fps": self.fps,
                      "fmt": pyvirtualcam.PixelFormat.RGB, "print_fps": False}
                if backend:
                    kw["backend"] = backend
                cam = pyvirtualcam.Camera(**kw)
                self.backend = backend or "auto"
                self.device = getattr(cam, "device", "") or "Virtual camera"
                return cam
            except Exception as e:
                last = e
        raise RuntimeError(f"No hay cámara virtual disponible ({last})" if last else
                           "No hay cámara virtual disponible")

    def _run(self):
        try:
            cam = self._open()
        except Exception as e:
            self.error = str(e)[:200]
            self.active = False
            return
        self.active = True
        self.error = ""
        try:
            while not self._stop.is_set():
                with self._wake:
                    if self._frame is None:
                        self._wake.wait(0.35)
                    data = self._frame
                    self._frame = None
                repeat = data is None
                if repeat:
                    data = self._last
                    if not data:
                        continue
                    if self.last_frame_at and time.time() - self.last_frame_at > IDLE_KEEP:
                        break                 # el móvil se fue: soltamos la cámara
                else:
                    self._last = data
                    self._preview = data
                if not self._send(cam, data, repeat):
                    break
        finally:
            try:
                cam.close()
            except Exception:
                pass
            self.active = False

    def _send(self, cam, data, repeat):
        t0 = time.perf_counter()
        try:
            img = Image.open(io.BytesIO(data))
            img.load()
            if img.mode != "RGB":
                img = img.convert("RGB")
            if img.size != (self.w, self.h):
                img = _fit(img, self.w, self.h)
            arr = _rgb_array(img)
            if self.mirror:
                arr = np.ascontiguousarray(arr[:, ::-1])
            cam.send(arr)
            self.decode_ms = (time.perf_counter() - t0) * 1000
            cam.sleep_until_next_frame()
            if not repeat:
                self.sent += 1
            self._fails = 0
            self.error = ""          # un fotograma bueno limpia el aviso anterior
            return True
        except Exception as e:
            # Un JPEG roto no debe tumbar la emisión: se aguanta y se sigue.
            self._fails += 1
            self.error = f"fotograma: {e}"[:160]
            self.decode_ms = (time.perf_counter() - t0) * 1000
            time.sleep(0.02)
            return self._fails < 15 and not self._stop.is_set()


bridge = CameraBridge()
