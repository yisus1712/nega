"""Lectura real de baterías de periféricos inalámbricos (Logitech HID++, G435, Bluetooth PnP y bandeja viva)."""
from __future__ import annotations

import base64
import ctypes
import ctypes.wintypes as wt
import json
import os
import re
import subprocess
import threading
import time
import winreg

import psutil

setupapi = ctypes.WinDLL("setupapi", use_last_error=True)
hid = ctypes.WinDLL("hid", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)


class _GUID(ctypes.Structure):
    _fields_ = [("Data1", wt.DWORD), ("Data2", wt.WORD), ("Data3", wt.WORD), ("Data4", ctypes.c_ubyte * 8)]


class _DID(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("InterfaceClassGuid", _GUID), ("Flags", wt.DWORD), ("Reserved", ctypes.c_void_p)]


class _HIDD_ATTR(ctypes.Structure):
    _fields_ = [("Size", wt.DWORD), ("VendorID", wt.USHORT), ("ProductID", wt.USHORT), ("VersionNumber", wt.USHORT)]


class _HIDP_CAPS(ctypes.Structure):
    _fields_ = [
        ("Usage", wt.USHORT), ("UsagePage", wt.USHORT),
        ("InputReportByteLength", wt.USHORT), ("OutputReportByteLength", wt.USHORT), ("FeatureReportByteLength", wt.USHORT),
        ("Reserved", wt.USHORT * 17), ("NumberLinkCollectionNodes", wt.USHORT),
        ("NumberInputButtonCaps", wt.USHORT), ("NumberInputValueCaps", wt.USHORT), ("NumberInputDataIndices", wt.USHORT),
        ("NumberOutputButtonCaps", wt.USHORT), ("NumberOutputValueCaps", wt.USHORT), ("NumberOutputDataIndices", wt.USHORT),
        ("NumberFeatureButtonCaps", wt.USHORT), ("NumberFeatureValueCaps", wt.USHORT), ("NumberFeatureDataIndices", wt.USHORT),
    ]


class _OVERLAPPED(ctypes.Structure):
    _fields_ = [
        ("Internal", ctypes.c_void_p), ("InternalHigh", ctypes.c_void_p),
        ("Offset", wt.DWORD), ("OffsetHigh", wt.DWORD), ("hEvent", wt.HANDLE),
    ]


hid.HidD_GetHidGuid.argtypes = [ctypes.POINTER(_GUID)]
hid.HidD_GetAttributes.argtypes = [ctypes.c_void_p, ctypes.POINTER(_HIDD_ATTR)]
hid.HidD_GetPreparsedData.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
hid.HidP_GetCaps.argtypes = [ctypes.c_void_p, ctypes.POINTER(_HIDP_CAPS)]
hid.HidD_FreePreparsedData.argtypes = [ctypes.c_void_p]
hid.HidD_GetProductString.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wt.ULONG]
setupapi.SetupDiGetClassDevsW.argtypes = [ctypes.POINTER(_GUID), wt.LPCWSTR, wt.HWND, wt.DWORD]
setupapi.SetupDiGetClassDevsW.restype = ctypes.c_void_p
setupapi.SetupDiEnumDeviceInterfaces.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(_GUID), wt.DWORD, ctypes.POINTER(_DID)]
setupapi.SetupDiGetDeviceInterfaceDetailW.argtypes = [ctypes.c_void_p, ctypes.POINTER(_DID), ctypes.c_void_p, wt.DWORD, ctypes.POINTER(wt.DWORD), ctypes.c_void_p]
setupapi.SetupDiDestroyDeviceInfoList.argtypes = [ctypes.c_void_p]
k32.CreateFileW.argtypes = [wt.LPCWSTR, wt.DWORD, wt.DWORD, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
k32.CreateFileW.restype = ctypes.c_void_p
k32.CloseHandle.argtypes = [ctypes.c_void_p]
k32.CreateEventW.restype = wt.HANDLE
k32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
k32.GetOverlappedResult.argtypes = [ctypes.c_void_p, ctypes.POINTER(_OVERLAPPED), ctypes.POINTER(wt.DWORD), wt.BOOL]
k32.CancelIoEx.argtypes = [ctypes.c_void_p, ctypes.POINTER(_OVERLAPPED)]

_INVALID_HANDLE = (None, -1, 0xFFFFFFFFFFFFFFFF, 0xFFFFFFFF)


def _mv_to_pct(mv: int) -> int:
    """Convierte milivoltios de batería Li-Ion/Li-Po (~3350..4180 mV) o AA (~1100..1550 mV) en %."""
    if mv <= 0:
        return 0
    if mv < 2200:
        # Pila AA (p. ej. G305 si reporta voltaje ~1100..1550 mV)
        return max(0, min(100, int(round((mv - 1080) * 100 / (1520 - 1080)))))
    return max(0, min(100, int(round((mv - 3350) * 100 / (4160 - 3350)))))


def _hid_xfer(h: int, pkt: bytes, in_len: int, timeout_ms: int = 160) -> bytes | None:
    ev_w = k32.CreateEventW(None, True, False, None)
    ev_r = k32.CreateEventW(None, True, False, None)
    ov_w = _OVERLAPPED(hEvent=ev_w)
    ov_r = _OVERLAPPED(hEvent=ev_r)
    rbuf = ctypes.create_string_buffer(in_len)
    rd = wt.DWORD()
    ok_r = k32.ReadFile(h, rbuf, in_len, ctypes.byref(rd), ctypes.byref(ov_r))
    wr = wt.DWORD()
    wbuf = ctypes.create_string_buffer(pkt, len(pkt))
    k32.WriteFile(h, wbuf, len(pkt), ctypes.byref(wr), ctypes.byref(ov_w))
    k32.WaitForSingleObject(ev_w, 120)
    res = None
    if ok_r or k32.WaitForSingleObject(ev_r, timeout_ms) == 0:
        if k32.GetOverlappedResult(h, ctypes.byref(ov_r), ctypes.byref(rd), False):
            res = bytes(rbuf[:rd.value])
    if res is None:
        k32.CancelIoEx(h, ctypes.byref(ov_r))
    k32.CloseHandle(ev_w)
    k32.CloseHandle(ev_r)
    return res


def _hidpp_call(h: int, rid: int, olen: int, ilen: int, dev_idx: int, feat_idx: int, func_sw: int, payload: bytes = b"", timeout_ms: int = 85) -> bytes | None:
    pkt = bytearray(olen)
    pkt[0] = rid
    pkt[1] = dev_idx
    pkt[2] = feat_idx
    pkt[3] = func_sw
    if payload:
        pkt[4:4 + len(payload)] = payload[: max(0, olen - 4)]
    rep = _hid_xfer(h, bytes(pkt), ilen, timeout_ms=timeout_ms)
    if not rep or len(rep) < 5 or rep[1] != dev_idx:
        return None
    if rep[2] == 0x8F:
        return None
    if rep[2] == feat_idx and (rep[3] & 0x0F) == (func_sw & 0x0F):
        return rep
    return None


def _hidpp_get_feature(h: int, rid: int, olen: int, ilen: int, dev_idx: int, feat_id: int, timeout_ms: int = 85) -> tuple[bool, int]:
    """Devuelve (dispositivo_respondió, feature_index)."""
    pkt = bytearray(olen)
    pkt[0] = rid
    pkt[1] = dev_idx
    pkt[2] = 0x00
    pkt[3] = 0x0A
    pkt[4] = (feat_id >> 8) & 0xFF
    pkt[5] = feat_id & 0xFF
    rep = _hid_xfer(h, bytes(pkt), ilen, timeout_ms=timeout_ms)
    if not rep or len(rep) < 5 or rep[1] != dev_idx:
        return False, 0
    if rep[2] == 0x8F:
        return False, 0
    return True, int(rep[4])


def _clean_device_name(name: str) -> str:
    s = re.sub(r"\s+", " ", str(name or "")).strip()
    for pat in (r"\s+Wireless Gaming Mouse$", r"\s+Wireless Gaming Headset$", r"\s+LIGHTSPEED$", r"\s+Gaming Mouse$"):
        s = re.sub(pat, "", s, flags=re.IGNORECASE).strip()
    return s[:42] or "Dispositivo"


def _norm_key(name: str) -> str:
    s = _clean_device_name(name).lower()
    s = re.sub(r"^logitech\s+", "", s)
    return re.sub(r"[^a-z0-9]+", "", s)


def _iter_vid046d_paths():
    g = _GUID()
    hid.HidD_GetHidGuid(ctypes.byref(g))
    hdev = setupapi.SetupDiGetClassDevsW(ctypes.byref(g), None, None, 0x12)
    if hdev in _INVALID_HANDLE:
        return []
    paths = []
    try:
        did = _DID(cbSize=ctypes.sizeof(_DID))
        idx = 0
        while setupapi.SetupDiEnumDeviceInterfaces(hdev, None, ctypes.byref(g), idx, ctypes.byref(did)):
            idx += 1
            req = wt.DWORD()
            setupapi.SetupDiGetDeviceInterfaceDetailW(hdev, ctypes.byref(did), None, 0, ctypes.byref(req), None)
            if not req.value:
                continue
            buf = ctypes.create_string_buffer(req.value)
            ctypes.cast(buf, ctypes.POINTER(wt.DWORD))[0] = 8
            if setupapi.SetupDiGetDeviceInterfaceDetailW(hdev, ctypes.byref(did), buf, req.value, None, None):
                path = ctypes.wstring_at(ctypes.addressof(buf) + 4)
                if "vid_046d" in path.lower():
                    paths.append(path)
    finally:
        setupapi.SetupDiDestroyDeviceInfoList(hdev)
    return paths


def logitech_hidpp_batteries() -> list[dict]:
    """Lee porcentaje de batería en tiempo real vía HID++ 2.0 en receptores y dispositivos Logitech (G305, teclados, ratones)."""
    out: list[dict] = []
    seen_keys: set[str] = set()
    for path in _iter_vid046d_paths():
        h = k32.CreateFileW(path, 0xC0000000, 3, None, 3, 0x40000000, None)
        if h in _INVALID_HANDLE:
            continue
        try:
            attr = _HIDD_ATTR(Size=ctypes.sizeof(_HIDD_ATTR))
            if not hid.HidD_GetAttributes(h, ctypes.byref(attr)):
                continue
            pp = ctypes.c_void_p()
            caps = _HIDP_CAPS()
            if not hid.HidD_GetPreparsedData(h, ctypes.byref(pp)):
                continue
            try:
                hid.HidP_GetCaps(pp, ctypes.byref(caps))
            finally:
                hid.HidD_FreePreparsedData(pp)
            if caps.UsagePage != 0xFF00 or caps.OutputReportByteLength not in (7, 20):
                continue

            olen = int(caps.OutputReportByteLength)
            ilen = int(caps.InputReportByteLength)
            rid = 0x10 if olen == 7 else 0x11
            prod_buf = ctypes.create_unicode_buffer(128)
            hid.HidD_GetProductString(h, prod_buf, 256)
            fallback_name = prod_buf.value.strip() or f"Logitech {attr.ProductID:04X}"

            # Receptores multicanal usan índices 1..4; dispositivos directos usan 0xFF
            dev_indices = [1, 2, 3, 4, 0xFF] if olen == 20 else [1, 0xFF]
            for dev_idx in dev_indices:
                pct = None
                alive = True
                for fid, func_n, kind in ((0x1004, 1, "unified"), (0x1000, 0, "level"), (0x1001, 0, "volt")):
                    responded, fidx = _hidpp_get_feature(h, rid, olen, ilen, dev_idx, fid, timeout_ms=65)
                    if not responded:
                        alive = False
                        break
                    if not fidx:
                        continue
                    rep = _hidpp_call(h, rid, olen, ilen, dev_idx, fidx, (func_n << 4) | 0x0A, timeout_ms=90)
                    if not rep or len(rep) < 6:
                        continue
                    if kind in ("unified", "level"):
                        val = int(rep[4])
                        if 0 <= val <= 100:
                            pct = val
                            break
                    elif kind == "volt":
                        mv = (int(rep[4]) << 8) | int(rep[5])
                        pct = _mv_to_pct(mv)
                        break
                if not alive or pct is None:
                    continue

                dev_name = ""
                _, f_name = _hidpp_get_feature(h, rid, olen, ilen, dev_idx, 0x0005, timeout_ms=80)
                if f_name:
                    rname = _hidpp_call(h, rid, olen, ilen, dev_idx, f_name, 0x1A, timeout_ms=90)
                    if rname and len(rname) > 4:
                        dev_name = bytes(rname[4:]).split(b"\x00", 1)[0].decode("utf-8", errors="ignore").strip()
                label = _clean_device_name(dev_name or fallback_name)
                nk = _norm_key(label)
                if nk and nk not in seen_keys:
                    seen_keys.add(nk)
                    out.append({"name": label, "pct": int(pct), "bus": "hid"})
        except Exception:
            continue
        finally:
            k32.CloseHandle(h)
    return out


def _crc16_xmodem(data: bytes) -> int:
    crc = 0
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) & 0xFFFF if (crc & 0x8000) else (crc << 1) & 0xFFFF
    return crc


def g435_holtek_battery() -> dict | None:
    """Consulta el dongle Logitech G435 (046D:0ADF) y como alternativa headsetcontrol.exe."""
    for path in _iter_vid046d_paths():
        if "pid_0adf" not in path.lower() or "mi_00" not in path.lower():
            continue
        h = k32.CreateFileW(path, 0xC0000000, 3, None, 3, 0x40000000, None)
        if h in _INVALID_HANDLE:
            continue
        try:
            def frame(cmd: int, payload: bytes) -> bytes:
                body = bytearray(64)
                body[0] = cmd
                body[1] = len(payload)
                body[4:4 + len(payload)] = payload
                crc = _crc16_xmodem(bytes(body))
                body[2] = crc & 0xFF
                body[3] = (crc >> 8) & 0xFF
                return b"\x00" + bytes(body)

            _hid_xfer(h, frame(0x85, b"\x01"), 65, 120)
            _hid_xfer(h, frame(0x80, b"\xE1\x01"), 65, 120)
            rep = _hid_xfer(h, frame(0x80, b"\x31"), 65, 180)
            _hid_xfer(h, frame(0x80, b"\xE1\x00"), 65, 100)
            if rep and len(rep) >= 8 and rep[1] == 0x80:
                mv = int.from_bytes(rep[5:7], "little")
                if 2800 <= mv <= 4350:
                    return {"name": "Logitech G435", "pct": _mv_to_pct(mv), "bus": "hid"}
        except Exception:
            pass
        finally:
            k32.CloseHandle(h)

    hc = os.path.join(os.environ.get("LOCALAPPDATA", ""), "Programs", "BatteryHub", "headsetcontrol.exe")
    if os.path.isfile(hc):
        try:
            r = subprocess.run([hc, "-b", "-o", "json"], capture_output=True, text=True, timeout=1.5, creationflags=0x08000000)
            if r.returncode == 0 and r.stdout.strip():
                data = json.loads(r.stdout)
                devs = data.get("devices") if isinstance(data, dict) else []
                for d in devs or ():
                    bat = d.get("battery") or {}
                    lvl = bat.get("level")
                    if lvl is not None and int(lvl) >= 0:
                        return {"name": _clean_device_name(d.get("device") or "Auriculares"), "pct": int(lvl), "bus": "hid"}
        except Exception:
            pass
    return None


def pnp_bluetooth_batteries() -> list[dict]:
    """Lee dispositivos Bluetooth / BLE HID con batería reportada por Windows PnP (teclados, ratones, cascos BT)."""
    ps = (
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; "
        "Get-PnpDevice -Class Bluetooth,HIDClass -Status OK -ErrorAction SilentlyContinue | "
        "Where-Object { $_.InstanceId -like 'BTH*' } | ForEach-Object { "
        "$p = Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -ErrorAction SilentlyContinue; "
        "if ($p -and $p.Data -ne $null) { [PSCustomObject]@{ name=$_.FriendlyName; pct=[int]$p.Data } } "
        "} | ConvertTo-Json -Compress"
    )
    try:
        enc = base64.b64encode(ps.encode("utf-16le")).decode("ascii")
        r = subprocess.run(
            ["powershell", "-NoProfile", "-EncodedCommand", enc],
            capture_output=True, text=True, encoding="utf-8", errors="replace",
            timeout=2.5, creationflags=0x08000000,
        )
        txt = (r.stdout or "").strip()
        if not txt:
            return []
        data = json.loads(txt)
        if isinstance(data, dict):
            data = [data]
        out, seen = [], set()
        for x in data:
            nm = _clean_device_name(x.get("name") or "")
            pct = int(x.get("pct") or 0)
            nk = _norm_key(nm)
            if nm and nk and nk not in seen and 0 <= pct <= 100:
                seen.add(nk)
                out.append({"name": nm, "pct": pct, "bus": "bt"})
        return out[:6]
    except Exception:
        return []


def _parse_battery_text(raw: str) -> tuple[str, int] | None:
    txt = str(raw or "").replace("\r", "").strip()
    m = re.search(r"(\d{1,3})\s*%", txt)
    if not m:
        return None
    pct = int(m.group(1))
    if not (0 <= pct <= 100):
        return None
    lines = [ln.strip() for ln in txt.splitlines() if ln.strip()]
    name = lines[0] if lines else ""
    name = re.sub(r"[-·:\s]*\d{1,3}\s*%.*$", "", name).strip()
    name = _clean_device_name(name)
    if not name or "batteryhub" in name.lower() or "no se encontraron" in name.lower():
        return None
    return name, pct


def tray_tooltip_batteries(seen_keys: set[str]) -> list[dict]:
    """Respaldo desde tooltips vivos de utilidades de batería activas (p. ej. BatteryHub para G435)."""
    out: list[dict] = []
    local_seen = set(seen_keys)
    # 1) Tooltips en vivo UIA ya cacheados o visibles sin despertar el flyout
    try:
        from . import tray_native
        with tray_native._CACHE_LOCK:
            entry = tray_native._SNAPSHOT_CACHE.get(False)
            uia_items = list(entry[1]) if entry else []
        if not uia_items:
            uia_items = tray_native._read_win11_overflow_uia([], wake=False)
        for it in uia_items:
            parsed = _parse_battery_text(it.get("name") or "")
            if parsed:
                nm, pct = parsed
                nk = _norm_key(nm)
                if nk and nk not in local_seen:
                    local_seen.add(nk)
                    out.append({"name": nm, "pct": pct, "bus": "tray"})
    except Exception:
        pass

    # 2) Si BatteryHub está ejecutándose y algún dispositivo no respondió por HID ni UIA
    bh_running = any(
        (p.info.get("name") or "").lower() == "batteryhub.exe"
        for p in psutil.process_iter(["name"])
    )
    if not bh_running:
        return out
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\NotifyIconSettings") as root:
            i = 0
            while True:
                try:
                    sub = winreg.EnumKey(root, i)
                    i += 1
                except OSError:
                    break
                try:
                    with winreg.OpenKey(root, sub) as k:
                        exe, _ = winreg.QueryValueEx(k, "ExecutablePath")
                        if "batteryhub.exe" not in str(exe).lower():
                            continue
                        tip, _ = winreg.QueryValueEx(k, "InitialTooltip")
                        parsed = _parse_battery_text(tip)
                        if parsed:
                            nm, pct = parsed
                            nk = _norm_key(nm)
                            if nk and nk not in local_seen:
                                local_seen.add(nk)
                                out.append({"name": nm, "pct": pct, "bus": "tray"})
                except OSError:
                    continue
    except OSError:
        pass
    return out


_LAST_LOCK = threading.Lock()
_LAST_READINGS: dict[str, dict] = {}
_HID_IDLE_HOLD_SECS = 1800.0
_BT_GLITCH_HOLD_SECS = 45.0


def read_all() -> list[dict]:
    """Combina HID++ directo (Logitech), G435 Holtek, Bluetooth PnP y tooltips de batería activos; retiene periféricos en reposo."""
    from concurrent.futures import ThreadPoolExecutor
    res: list[dict] = []
    seen: set[str] = set()
    now = time.monotonic()

    def _add(item: dict | None) -> None:
        if not item:
            return
        nm = _clean_device_name(item.get("name") or "")
        pct = int(item.get("pct") or 0)
        nk = _norm_key(nm)
        bus = str(item.get("bus") or "hid")
        if nm and nk and nk not in seen and 0 <= pct <= 100:
            seen.add(nk)
            rec = {"name": nm, "pct": pct, "bus": bus, "idle": bool(item.get("idle", False))}
            res.append(rec)
            if not rec["idle"]:
                with _LAST_LOCK:
                    _LAST_READINGS[nk] = {"name": nm, "pct": pct, "bus": bus, "ts": now}

    with ThreadPoolExecutor(max_workers=3) as pool:
        f_hid = pool.submit(logitech_hidpp_batteries)
        f_g435 = pool.submit(g435_holtek_battery)
        f_pnp = pool.submit(pnp_bluetooth_batteries)
        for fut, is_list in ((f_hid, True), (f_g435, False), (f_pnp, True)):
            try:
                val = fut.result(timeout=2.6)
                if is_list:
                    for d in val or ():
                        _add(d)
                else:
                    _add(val)
            except Exception:
                pass
    for d in tray_tooltip_batteries(set(seen)):
        _add(d)

    # Si un ratón/auricular inalámbrico (p. ej. G305) entra en reposo a los 60 s, mantener su última lectura mientras el receptor USB siga conectado
    has_046d = None
    with _LAST_LOCK:
        stale_keys = []
        cached_entries = list(_LAST_READINGS.items())
    for nk, ent in cached_entries:
        if nk in seen:
            continue
        age = now - ent["ts"]
        bus = ent.get("bus", "hid")
        if bus in ("hid", "tray") and age <= _HID_IDLE_HOLD_SECS:
            if has_046d is None:
                try:
                    has_046d = bool(_iter_vid046d_paths())
                except Exception:
                    has_046d = False
            if has_046d or bus == "tray":
                res.append({"name": ent["name"], "pct": ent["pct"], "bus": bus, "idle": True})
                seen.add(nk)
            else:
                stale_keys.append(nk)
        elif bus == "bt" and age <= _BT_GLITCH_HOLD_SECS:
            res.append({"name": ent["name"], "pct": ent["pct"], "bus": "bt", "idle": True})
            seen.add(nk)
        elif age > max(_HID_IDLE_HOLD_SECS, _BT_GLITCH_HOLD_SECS):
            stale_keys.append(nk)
    if stale_keys:
        with _LAST_LOCK:
            for nk in stale_keys:
                _LAST_READINGS.pop(nk, None)
    return res[:6]
