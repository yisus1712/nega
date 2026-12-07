"""Wake-on-LAN (Magic Packet UDP) e info de red / Alexa para Nega."""
import ctypes
import ipaddress
import json
import re
import selectors
import socket
import subprocess
import threading
import time
import urllib.parse
import urllib.request
import winreg

_NET_CACHE = {"t": 0.0, "val": None}


def parse_mac(mac: str) -> str:
    """Normaliza una dirección MAC de 6 bytes a 12 caracteres hexadecimales."""
    clean = re.sub(r"[^0-9a-fA-F]", "", str(mac or ""))
    if len(clean) != 12:
        raise ValueError("MAC inválida (debe tener 12 dígitos hex, ej. 34-5A-60-48-90-A0)")
    return clean.upper()


def format_mac(mac: str, sep: str = "-") -> str:
    clean = parse_mac(mac)
    return sep.join(clean[i : i + 2] for i in range(0, 12, 2))


def build_magic_packet(mac: str) -> bytes:
    """Construye el paquete mágico WoL estándar de 102 bytes (6x FF + 16x MAC)."""
    raw = bytes.fromhex(parse_mac(mac))
    return b"\xff" * 6 + raw * 16


def _calc_broadcast(ip: str, mask: str) -> str:
    try:
        ip_b = socket.inet_aton(ip)
        m_b = socket.inet_aton(mask)
        b = bytes((ip_b[i] | (~m_b[i] & 0xFF)) for i in range(4))
        return socket.inet_ntoa(b)
    except Exception:
        return "255.255.255.255"


def fast_startup_enabled() -> bool:
    try:
        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
        ) as k:
            v, _ = winreg.QueryValueEx(k, "HiberbootEnabled")
            return bool(int(v))
    except Exception:
        return False


def primary_network_info(force: bool = False) -> dict:
    """Detecta IP local, broadcast, MAC real del adaptador activo y estado de Inicio rápido."""
    now = time.time()
    if not force and _NET_CACHE["val"]:
        # Preguntar a Windows tarda 1-4 s (PowerShell): con un dato guardado se responde ya
        # y, si es viejo, se actualiza aparte. Antes el QR y la app del móvil esperaban esos segundos.
        if now - _NET_CACHE["t"] >= 15.0 and not _NET_CACHE.get("busy"):
            _NET_CACHE["busy"] = True

            def _refresh():
                try:
                    _detect(time.time())
                finally:
                    _NET_CACHE["busy"] = False
            threading.Thread(target=_refresh, daemon=True).start()
        out = dict(_NET_CACHE["val"])
        out["fastStartup"] = fast_startup_enabled()
        return out
    return _detect(now)


def warm():
    """Rellena el dato de red en segundo plano al arrancar, para que nadie espere luego."""
    if not _NET_CACHE["val"]:
        threading.Thread(target=lambda: _detect(time.time()), daemon=True).start()


def _detect(now: float) -> dict:
    info = {
        "interface": "",
        "ip": "",
        "mask": "255.255.255.0",
        "broadcast": "255.255.255.255",
        "mac": "",
        "macColon": "",
        "fastStartup": fast_startup_enabled(),
    }
    try:
        ps = (
            "Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -ne $null } | Select-Object -First 1 | "
            "ForEach-Object { $a = Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; "
            "$ip = $_.IPv4Address[0]; "
            "[PSCustomObject]@{ iface=$_.InterfaceAlias; ip=$ip.IPAddress; prefix=$ip.PrefixLength; mac=$a.MacAddress } | ConvertTo-Json -Compress }"
        )
        r = subprocess.run(
            ["powershell", "-NoProfile", "-Command", ps],
            capture_output=True, text=True, timeout=4, creationflags=0x08000000,
        )
        raw = (r.stdout or "").strip()
        if raw.startswith("{"):
            data = json.loads(raw)
            ip = str(data.get("ip") or "")
            prefix = int(data.get("prefix") or 24)
            mask_int = (0xFFFFFFFF << (32 - prefix)) & 0xFFFFFFFF if 0 <= prefix <= 32 else 0xFFFFFF00
            mask = socket.inet_ntoa(mask_int.to_bytes(4, "big"))
            mac = str(data.get("mac") or "")
            info.update({
                "interface": str(data.get("iface") or ""),
                "ip": ip,
                "mask": mask,
                "broadcast": _calc_broadcast(ip, mask) if ip else "255.255.255.255",
                "mac": format_mac(mac, "-") if mac else "",
                "macColon": format_mac(mac, ":") if mac else "",
            })
    except Exception:
        pass
    _NET_CACHE["t"] = now
    _NET_CACHE["val"] = dict(info)
    return info


def send_magic_packet(mac: str, broadcast: str = "255.255.255.255", port: int = 9):
    """Envía UDP Magic Packet a la dirección broadcast de la red local (puertos 9 y 7)."""
    try:
        pkt = build_magic_packet(mac)
        targets = []
        for dst in (broadcast, "255.255.255.255"):
            if not dst:
                continue
            try:
                ip = str(ipaddress.IPv4Address(str(dst).strip()))
            except Exception:
                continue
            if ip not in targets:
                targets.append(ip)
        if not targets:
            return False, "Dirección broadcast IPv4 inválida."
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
            for dst in targets:
                for p in ({int(port), 9, 7}):
                    s.sendto(pkt, (dst, p))
        return True, f"Magic Packet Wake-on-LAN enviado a {format_mac(mac, ':')} ({', '.join(targets)})"
    except Exception as e:
        return False, str(e)


def request_disable_fast_startup():
    """Lanza el diálogo UAC estándar de Windows para poner HiberbootEnabled=0."""
    try:
        params = 'add "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Power" /v HiberbootEnabled /t REG_DWORD /d 0 /f'
        rc = ctypes.windll.shell32.ShellExecuteW(None, "runas", "reg.exe", params, None, 0)
        return int(rc) > 32
    except Exception:
        return False


# ---- Preparar el PC para encenderse a distancia (una sola ventana de permiso) ----
# Lo que Windows y la tarjeta de red necesitan para que el paquete mágico encienda el PC
# apagado del todo. La BIOS no se puede tocar desde Windows: eso queda como paso a mano.
_READY_PS = r"""
$ErrorActionPreference = 'SilentlyContinue'
$cfg = Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -ne $null } | Select-Object -First 1
$name = $cfg.InterfaceAlias
$a = Get-NetAdapter -Name $name
$props = @{}
Get-NetAdapterAdvancedProperty -Name $name | ForEach-Object { $props[$_.RegistryKeyword] = [string]($_.RegistryValue -join ',') }
$armed = (powercfg /devicequery wake_armed) -join "`n"
$hb = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power').HiberbootEnabled
[PSCustomObject]@{
  iface = $name; desc = $a.InterfaceDescription; media = [string]$a.PhysicalMediaType; wifi = ($a.PhysicalMediaType -match '802.11')
  magic = $props['*WakeOnMagicPacket']; s5 = $props['S5WakeOnLan']; linkSpeed = $props['WolShutdownLinkSpeed']
  armed = ($armed -like ('*' + $a.InterfaceDescription + '*')); fastStartup = ($hb -eq 1)
} | ConvertTo-Json -Compress
"""

_PREPARE_PS = r"""
$ErrorActionPreference = 'SilentlyContinue'
$log = New-Object System.Collections.Generic.List[string]
$cfg = Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -ne $null } | Select-Object -First 1
$name = $cfg.InterfaceAlias
$a = Get-NetAdapter -Name $name
# 1) Inicio rápido fuera: con él, «apagar» es hibernar y la tarjeta no escucha
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power' -Name HiberbootEnabled -Value 0 -Type DWord
$log.Add('fastStartupOff')
# 2) La tarjeta de red escucha el paquete mágico, también con el PC apagado (S5)
foreach ($kw in @('*WakeOnMagicPacket','S5WakeOnLan')) {
  if (Get-NetAdapterAdvancedProperty -Name $name -RegistryKeyword $kw) {
    Set-NetAdapterAdvancedProperty -Name $name -RegistryKeyword $kw -RegistryValue 1 -NoRestart
    $log.Add($kw)
  }
}
# 3) Windows deja que esa tarjeta despierte el equipo
powercfg /deviceenablewake "$($a.InterfaceDescription)" | Out-Null
$log.Add('deviceenablewake')
Set-Content -Path $args[0] -Value (($log -join ',')) -Encoding UTF8
"""


def readiness() -> dict:
    """Qué falta en este PC para el Wake-on-LAN (sin pedir permisos)."""
    try:
        r = subprocess.run(["powershell", "-NoProfile", "-Command", _READY_PS],
                           capture_output=True, text=True, timeout=8, creationflags=0x08000000)
        raw = (r.stdout or "").strip()
        d = json.loads(raw[raw.index("{"):]) if "{" in raw else {}
    except Exception:
        d = {}
    def on(v):
        return str(v or "").strip() in ("1",)
    has_s5 = d.get("s5") not in (None, "")
    return {
        "iface": d.get("iface") or "", "desc": d.get("desc") or "",
        "wifi": bool(d.get("wifi")),
        "magic": on(d.get("magic")),
        "s5": on(d.get("s5")) if has_s5 else None,
        "armed": bool(d.get("armed")),
        "fastStartupOff": not bool(d.get("fastStartup")),
    }


def request_prepare(result_path) -> bool:
    """Abre la ventana de permiso de Windows y prepara red y energía para el Wake-on-LAN."""
    try:
        from pathlib import Path
        rp = Path(result_path)
        rp.parent.mkdir(parents=True, exist_ok=True)
        try:
            rp.unlink()
        except FileNotFoundError:
            pass
        script = rp.with_name("wol-preparar.ps1")
        script.write_text(_PREPARE_PS, encoding="utf-8-sig")
        params = f'-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "{script}" "{rp}"'
        rc = ctypes.windll.shell32.ShellExecuteW(None, "runas", "powershell.exe", params, None, 0)
        return int(rc) > 32
    except Exception:
        return False


def _is_public_webhook_host(host: str) -> bool:
    h = str(host or "").strip().lower()
    if not h or h in ("localhost", "localhost.localdomain") or h.endswith(".local"):
        return False
    try:
        infos = socket.getaddrinfo(h, None, proto=socket.IPPROTO_TCP)
    except Exception:
        return False
    if not infos:
        return False
    for _, _, _, _, sockaddr in infos:
        try:
            ip = ipaddress.ip_address(sockaddr[0])
            if ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_multicast or ip.is_reserved or ip.is_unspecified:
                return False
        except Exception:
            return False
    return True


def trigger_webhook(url: str):
    """Dispara una URL webhook (p. ej. Voice Monkey) si está configurada."""
    u = str(url or "").strip()
    if not u:
        return False, "No hay URL webhook configurada."
    parsed = urllib.parse.urlparse(u)
    if parsed.scheme not in ("https", "http") or not parsed.hostname:
        return False, "La URL debe empezar por https:// o http://"
    if not _is_public_webhook_host(parsed.hostname):
        return False, "Destino webhook bloqueado (solo hosts públicos en Internet)."
    try:
        req = urllib.request.Request(u, headers={"User-Agent": "Nega-WoL/1.0"})
        with urllib.request.urlopen(req, timeout=6) as resp:
            return 200 <= resp.status < 400, f"Webhook respondió HTTP {resp.status}"
    except Exception as e:
        return False, str(e)[:140]


def listen_for_magic_packet(timeout: float = 15.0, target_mac: str = None, ports=(9, 7)):
    """Escucha en UDP puertos 9/7 si llega un Magic Packet real desde Alexa / Voice Monkey por la LAN."""
    want = parse_mac(target_mac) if target_mac else None
    sel = selectors.DefaultSelector()
    socks = []
    for p in ports:
        try:
            s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
            s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            s.setblocking(False)
            s.bind(("0.0.0.0", int(p)))
            sel.register(s, selectors.EVENT_READ, data=int(p))
            socks.append(s)
        except Exception:
            pass
    if not socks:
        return {"ok": False, "detected": False, "msg": "No se pudo abrir los puertos UDP 9/7 en este equipo."}
    deadline = time.time() + max(1.0, float(timeout))
    try:
        while time.time() < deadline:
            events = sel.select(timeout=min(0.4, max(0.05, deadline - time.time())))
            for key, _ in events:
                try:
                    data, addr = key.fileobj.recvfrom(512)
                except Exception:
                    continue
                idx = data.find(b"\xff" * 6)
                if idx >= 0 and len(data) >= idx + 102:
                    mac_raw = data[idx + 6 : idx + 12]
                    if data[idx + 6 : idx + 102] == mac_raw * 16:
                        mac_hex = mac_raw.hex().upper()
                        if not want or mac_hex == want:
                            return {
                                "ok": True,
                                "detected": True,
                                "fromIp": addr[0],
                                "port": key.data,
                                "mac": format_mac(mac_hex, ":"),
                                "msg": f"Paquete recibido desde {addr[0]} (UDP:{key.data}) para {format_mac(mac_hex, ':')}. ¡El extensor deja pasar WoL!",
                            }
        return {
            "ok": False,
            "detected": False,
            "msg": "No llegó ningún Magic Packet en este tiempo. Revisa la Skill/Echo o si el Extensor 2 filtra broadcast UDP.",
        }
    finally:
        for s in socks:
            try:
                sel.unregister(s)
            except Exception:
                pass
            try:
                s.close()
            except Exception:
                pass
