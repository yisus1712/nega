"""Certificado TLS autofirmado para el acceso móvil por HTTPS/WSS (LAN).

Se genera localmente (sin red), cubre las IP locales del PC y se regenera solo
si cambian esas IP o si el certificado caduca. El móvil avisa la primera vez y
hay que aceptar el certificado una vez.
"""
import datetime
import ipaddress
import json
import socket
import ssl
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def _valid_ipv4_list(ips: list[str] | None) -> list[str]:
    out = ["127.0.0.1"]
    seen = {"127.0.0.1"}
    candidates = list(ips or [])
    if not candidates:
        try:
            for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
                candidates.append(info[4][0])
        except Exception:
            pass
    for raw in candidates:
        try:
            ip_obj = ipaddress.IPv4Address(str(raw).strip())
            if not ip_obj.is_unspecified and not ip_obj.is_multicast:
                s = str(ip_obj)
                if s not in seen:
                    seen.add(s)
                    out.append(s)
        except Exception:
            continue
    return sorted(out)


def _generate_cert_pair(ips: list[str]) -> tuple[bytes, bytes]:
    # Primero, firmado por la autoridad local (el móvil que confía en ella no avisa)
    try:
        from . import localca
        return localca.issue_leaf(ips, "Nega LAN")
    except Exception:
        pass
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Nega LAN")])
    now = datetime.datetime.now(datetime.timezone.utc)
    san = [x509.DNSName("localhost"), x509.DNSName(socket.gethostname() or "localhost")]
    for ip in ips:
        try:
            san.append(x509.IPAddress(ipaddress.ip_address(ip)))
        except ValueError:
            pass
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(minutes=5))
        .not_valid_after(now + datetime.timedelta(days=300))
        .add_extension(x509.SubjectAlternativeName(san), critical=False)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
        .sign(key, hashes.SHA256())
    )
    key_pem = key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption())
    cert_pem = cert.public_bytes(serialization.Encoding.PEM)
    return cert_pem, key_pem


def _ca_available() -> bool:
    try:
        from . import localca
        localca.ensure()
        return True
    except Exception:
        return False


def _is_ca_cert(cert_pem: bytes) -> bool:
    return cert_pem.count(b"BEGIN CERTIFICATE") > 1


def ensure_lan_ssl_context(ips: list[str] | None = None, cert_dir: Path | None = None) -> ssl.SSLContext:
    """SSLContext TLS 1.2+ con certificado local; se regenera si cambian las IP o caduca."""
    cdir = Path(cert_dir) if cert_dir else (ROOT / "datos" / "certs")
    cdir.mkdir(parents=True, exist_ok=True)
    cert_path = cdir / "lan-cert.pem"
    key_path = cdir / "lan-key.pem"
    meta_path = cdir / "lan-meta.json"

    want_ips = _valid_ipv4_list(ips)
    need_regen = not (cert_path.is_file() and key_path.is_file() and meta_path.is_file())
    if not need_regen:
        try:
            meta = json.loads(meta_path.read_text(encoding="utf-8"))
            age = time.time() - float(meta.get("created", 0))
            if meta.get("ips") != want_ips or age > 300 * 86400 or age < 0:
                need_regen = True
            elif not meta.get("ca") and _ca_available():
                need_regen = True  # certificado antiguo autofirmado: pasa a la autoridad local
        except Exception:
            need_regen = True

    if not need_regen:
        try:
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.minimum_version = ssl.TLSVersion.TLSv1_2
            ctx.load_cert_chain(str(cert_path), str(key_path))
            return ctx
        except Exception:
            need_regen = True

    cert_pem, key_pem = _generate_cert_pair(want_ips)
    cert_path.write_bytes(cert_pem)
    key_path.write_bytes(key_pem)
    try:
        key_path.chmod(0o600)
    except Exception:
        pass
    meta_path.write_text(json.dumps({"ips": want_ips, "created": time.time(), "ca": _is_ca_cert(cert_pem)}, indent=2), encoding="utf-8")

    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_cert_chain(str(cert_path), str(key_path))
    return ctx
