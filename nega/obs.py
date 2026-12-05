"""Cliente ligero OBS WebSocket v5 (auto-lee config local de OBS Studio)."""
import asyncio
import base64
import hashlib
import json
import os
import time
import uuid
import aiohttp

_CONF_PATH = os.path.join(
    os.environ.get("APPDATA", ""),
    "obs-studio", "plugin_config", "obs-websocket", "config.json"
)


class _ObsClient:
    def __init__(self):
        self.url = "ws://127.0.0.1:4455"
        self.password = ""
        self.configured = False
        self.connected = False
        self.recording = False
        self.paused = False
        self.streaming = False
        self.rec_time = ""
        self.stream_time = ""
        self.scene = ""
        self.scenes = []
        self._ws = None
        self._lock = asyncio.Lock()
        self._pending = {}
        self._task = None
        self._last_err = ""
        self._last_try = 0.0
        self._sess = None
        self._reload_conf()

    def _reload_conf(self, url="", password=""):
        conf_url = url.strip() if url else ""
        conf_pw = password if password else ""
        if not conf_url and os.path.isfile(_CONF_PATH):
            try:
                with open(_CONF_PATH, "r", encoding="utf-8") as f:
                    d = json.load(f)
                port = int(d.get("server_port") or 4455)
                conf_url = f"ws://127.0.0.1:{port}"
                if not conf_pw and d.get("auth_required"):
                    conf_pw = str(d.get("server_password") or "")
                self.configured = bool(d.get("server_enabled", True))
            except Exception:
                pass
        if conf_url:
            self.url = conf_url
        if conf_pw or password != "":
            self.password = conf_pw

    def status_dict(self):
        return {
            "configured": self.configured or os.path.isfile(_CONF_PATH),
            "connected": self.connected,
            "recording": self.recording,
            "paused": self.paused,
            "streaming": self.streaming,
            "recTime": self.rec_time,
            "streamTime": self.stream_time,
            "scene": self.scene,
            "scenes": list(self.scenes),
            "url": self.url,
            "error": self._last_err,
        }

    async def poll(self, url="", password=""):
        self._reload_conf(url, password)
        if not self.connected:
            now = time.time()
            if now - self._last_try >= 6.0:
                self._last_try = now
                await self._connect_once()
        if self.connected and self._ws and not self._ws.closed:
            try:
                r = await self._req("GetRecordStatus")
                if r:
                    self.recording = bool(r.get("outputActive"))
                    self.paused = bool(r.get("outputPaused"))
                    self.rec_time = str(r.get("outputTimecode") or "")[:8] if self.recording else ""
                s = await self._req("GetStreamStatus")
                if s:
                    self.streaming = bool(s.get("outputActive"))
                    self.stream_time = str(s.get("outputTimecode") or "")[:8] if self.streaming else ""
                sc = await self._req("GetCurrentProgramScene")
                if sc:
                    self.scene = str(sc.get("currentProgramSceneName") or "")
                sl = await self._req("GetSceneList")
                if sl:
                    self.scenes = [str(x.get("sceneName") or "") for x in (sl.get("scenes") or []) if x.get("sceneName")]
            except Exception as e:
                self._last_err = str(e)[:80]
                await self._drop()
        return self.status_dict()

    async def _connect_once(self):
        async with self._lock:
            if self.connected and self._ws and not self._ws.closed:
                return
            sess = None
            try:
                timeout = aiohttp.ClientTimeout(total=0.6)
                sess = aiohttp.ClientSession(timeout=timeout)
                ws = await sess.ws_connect(self.url, heartbeat=15)
                hello = await asyncio.wait_for(ws.receive_json(), timeout=0.8)
                if hello.get("op") != 0:
                    await ws.close()
                    await sess.close()
                    return
                ident = {"op": 1, "d": {"rpcVersion": 1, "eventSubscriptions": 0}}
                auth = (hello.get("d") or {}).get("authentication")
                if auth:
                    pw = self.password or ""
                    sha = hashlib.sha256((pw + auth["salt"]).encode("utf-8")).digest()
                    b64 = base64.b64encode(sha).decode("ascii")
                    h2 = hashlib.sha256((b64 + auth["challenge"]).encode("utf-8")).digest()
                    ident["d"]["authentication"] = base64.b64encode(h2).decode("ascii")
                await ws.send_json(ident)
                identified = await asyncio.wait_for(ws.receive_json(), timeout=0.8)
                if identified.get("op") != 2:
                    self._last_err = "Auth OBS fallida"
                    await ws.close()
                    await sess.close()
                    return
                self._sess = sess
                self._ws = ws
                self.connected = True
                self._last_err = ""
                self._task = asyncio.create_task(self._reader())
            except Exception as e:
                self._last_err = str(e)[:80] or "Sin conexión"
                self.connected = False
                self.recording = False
                self.streaming = False
                if sess:
                    try:
                        await sess.close()
                    except Exception:
                        pass

    async def _drop(self):
        self.connected = False
        self.recording = False
        self.paused = False
        self.streaming = False
        self.rec_time = ""
        self.stream_time = ""
        self.scene = ""
        self.scenes = []
        for fut in self._pending.values():
            if not fut.done():
                fut.cancel()
        self._pending.clear()
        cur = asyncio.current_task()
        if self._task and self._task is not cur:
            self._task.cancel()
        self._task = None
        if getattr(self, "_ws", None):
            try:
                await self._ws.close()
            except Exception:
                pass
            self._ws = None
        if getattr(self, "_sess", None):
            try:
                await self._sess.close()
            except Exception:
                pass
            self._sess = None

    async def _reader(self):
        try:
            async for msg in self._ws:
                if msg.type != aiohttp.WSMsgType.TEXT:
                    continue
                data = json.loads(msg.data)
                if data.get("op") == 7:
                    d = data.get("d") or {}
                    rid = d.get("requestId")
                    fut = self._pending.pop(rid, None)
                    if fut and not fut.done():
                        fut.set_result(d)
        except Exception:
            pass
        finally:
            await self._drop()

    async def _req(self, req_type, req_data=None):
        if not self._ws or self._ws.closed:
            return None
        rid = str(uuid.uuid4())
        fut = asyncio.get_running_loop().create_future()
        self._pending[rid] = fut
        payload = {"op": 6, "d": {"requestType": req_type, "requestId": rid}}
        if req_data:
            payload["d"]["requestData"] = req_data
        try:
            await self._ws.send_json(payload)
            res = await asyncio.wait_for(fut, timeout=1.2)
            st = res.get("requestStatus") or {}
            if st.get("result"):
                return res.get("responseData") or {}
            return None
        except Exception:
            return None
        finally:
            self._pending.pop(rid, None)

    async def command(self, name, arg="", url="", password=""):
        self._reload_conf(url, password)
        if not self.connected:
            await self._connect_once()
        if not self.connected:
            return {"ok": False, "error": "OBS no conectado"}
        res = None
        if name == "rec_toggle":
            res = await self._req("ToggleRecord")
        elif name == "rec_pause":
            res = await self._req("ToggleRecordPause")
        elif name == "stream_toggle":
            res = await self._req("ToggleStream")
        elif name == "replay_save":
            res = await self._req("SaveReplayBuffer")
        elif name == "scene" and arg:
            res = await self._req("SetCurrentProgramScene", {"sceneName": str(arg)})
        await self.poll(url, password)
        return {"ok": res is not None, "obs": self.status_dict()}


_CLIENT = _ObsClient()


async def poll(url="", password=""):
    return await _CLIENT.poll(url, password)


def snapshot():
    return _CLIENT.status_dict()


async def command(name, arg="", url="", password=""):
    return await _CLIENT.command(name, arg, url, password)
