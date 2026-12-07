"""Certificado autofirmado para servir la app del móvil por HTTPS dentro de casa.

Hace falta para la cámara: Safari (iOS) y Chrome no dan acceso a la cámara desde
http://192.168.x.x, solo desde HTTPS. El certificado es de un año largo, cubre las
IP locales del PC y se regenera solo si cambian. La primera vez el móvil avisa y
hay que aceptar una vez.
"""
import datetime
import ipaddress
import json
import socket
import ssl
from pathlib import Path

DIR = Path(__file__).resolve().parent.parent / "datos" / "tls"
CERT = DIR / "nega.pem"
KEY = DIR / "nega.key"
STAMP = DIR / "ips.json"


def local_ips():
    ips = {"127.0.0.1"}
    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
            ip = info[4][0]
            if ip and not ip.startswith("169.254."):
                ips.add(ip)
    except Exception:
        pass
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            s.connect(("8.8.8.8", 80))
            ips.add(s.getsockname()[0])
        finally:
            s.close()
    except Exception:
        pass
    return sorted(i for i in ips if i)


def ensure():
    """Devuelve (cert, key) creando el par si falta o si cambió la IP del PC."""
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    ips = local_ips()
    try:
        old = json.loads(STAMP.read_text(encoding="utf-8"))
    except Exception:
        old = None
    try:
        from . import localca
    except Exception:
        localca = None
    if CERT.is_file() and KEY.is_file():
        if localca is not None:
            try:
                if localca.leaf_ok(CERT, ips):
                    return str(CERT), str(KEY)
            except Exception:
                pass
        elif old == ips:
            return str(CERT), str(KEY)

    DIR.mkdir(parents=True, exist_ok=True)
    # Firmado por la autoridad local (sin aviso en el móvil que confía en ella)
    if localca is not None:
        try:
            chain, key_pem = localca.issue_leaf(ips, "Nega local")
            KEY.write_bytes(key_pem)
            CERT.write_bytes(chain)
            STAMP.write_text(json.dumps(ips), encoding="utf-8")
            try:
                KEY.chmod(0o600)
            except Exception:
                pass
            return str(CERT), str(KEY)
        except Exception:
            pass
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Nega local")])
    now = datetime.datetime.now(datetime.timezone.utc)
    san = [x509.DNSName("localhost")]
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
        .not_valid_before(now - datetime.timedelta(days=1))
        .not_valid_after(now + datetime.timedelta(days=397))
        .add_extension(x509.SubjectAlternativeName(san), critical=False)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
        .sign(key, hashes.SHA256())
    )
    KEY.write_bytes(key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption()))
    CERT.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    STAMP.write_text(json.dumps(ips), encoding="utf-8")
    try:
        KEY.chmod(0o600)
    except Exception:
        pass
    return str(CERT), str(KEY)


def context():
    """SSLContext listo para aiohttp, o None si no se pudo preparar."""
    try:
        cert, key = ensure()
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, key)
        return ctx
    except Exception:
        return None
