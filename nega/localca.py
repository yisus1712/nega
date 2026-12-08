"""Autoridad de certificación local de Nega, limitada a la red de casa.

Por qué existe: con un certificado autofirmado el móvil avisa de «sitio peligroso»
y el iPhone no puede descargar el icono al añadir Nega a la pantalla de inicio (sale
una «N»). Si el móvil confía una vez en esta autoridad, las conexiones por la IP del
PC salen como seguras y el icono se descarga bien.

Seguridad: la autoridad lleva NameConstraints críticas. Aunque alguien robara su clave
del PC, solo podría firmar certificados para IP privadas (10/8, 172.16/12, 192.168/16,
100.64/10, 127/8), «localhost» y nombres «.local». Ningún sitio de Internet. La clave
no sale nunca del PC y se genera aquí, sin red.
"""
import datetime
import hashlib
import ipaddress
import plistlib
import socket
import uuid
from pathlib import Path

from .paths import DATA_DIR

DIR = DATA_DIR / "ca"
CA_CERT = DIR / "nega-ca.pem"
CA_KEY = DIR / "nega-ca.key"

# Apple no acepta certificados de servidor de más de 825 días (ni con autoridad propia).
LEAF_DAYS = 397
CA_DAYS = 3650
PERMITTED_NETS = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "100.64.0.0/10", "127.0.0.0/8"]
PERMITTED_DNS = ["localhost", "local"]


def _now():
    return datetime.datetime.now(datetime.timezone.utc)


def _load():
    from cryptography import x509
    from cryptography.hazmat.primitives import serialization
    cert = x509.load_pem_x509_certificate(CA_CERT.read_bytes())
    key = serialization.load_pem_private_key(CA_KEY.read_bytes(), password=None)
    return cert, key


def _create():
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import NameOID

    key = ec.generate_private_key(ec.SECP256R1())
    host = (socket.gethostname() or "PC")[:40]
    name = x509.Name([
        x509.NameAttribute(NameOID.COMMON_NAME, f"Nega · {host}"),
        x509.NameAttribute(NameOID.ORGANIZATION_NAME, "Nega (solo red local)"),
    ])
    now = _now()
    permitted = [x509.IPAddress(ipaddress.ip_network(n)) for n in PERMITTED_NETS]
    permitted += [x509.DNSName(d) for d in PERMITTED_DNS]
    ski = x509.SubjectKeyIdentifier.from_public_key(key.public_key())
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1))
        .not_valid_after(now + datetime.timedelta(days=CA_DAYS))
        .add_extension(x509.BasicConstraints(ca=True, path_length=0), critical=True)
        .add_extension(x509.KeyUsage(
            digital_signature=True, content_commitment=False, key_encipherment=False,
            data_encipherment=False, key_agreement=False, key_cert_sign=True, crl_sign=True,
            encipher_only=False, decipher_only=False), critical=True)
        .add_extension(x509.NameConstraints(permitted_subtrees=permitted, excluded_subtrees=None), critical=True)
        .add_extension(ski, critical=False)
        .sign(key, hashes.SHA256())
    )
    DIR.mkdir(parents=True, exist_ok=True)
    CA_KEY.write_bytes(key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    try:
        CA_KEY.chmod(0o600)
    except Exception:
        pass
    CA_CERT.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    return cert, key


def ensure():
    """(cert, key) de la autoridad; la crea si falta o le queda menos de un año."""
    try:
        cert, key = _load()
        left = cert.not_valid_after_utc - _now()
        if left > datetime.timedelta(days=365):
            return cert, key
    except Exception:
        pass
    return _create()


_FP_CACHE = ""


def fingerprint() -> str:
    """Huella SHA-256 del certificado de la autoridad (para saber si un certificado es suyo)."""
    global _FP_CACHE
    if _FP_CACHE:
        return _FP_CACHE
    from cryptography.hazmat.primitives import hashes
    cert, _ = ensure()
    _FP_CACHE = cert.fingerprint(hashes.SHA256()).hex()
    return _FP_CACHE


def _allowed_ip(ip) -> bool:
    try:
        a = ipaddress.ip_address(ip)
    except ValueError:
        return False
    return a.version == 4 and any(a in ipaddress.ip_network(n) for n in PERMITTED_NETS)


def issue_leaf(ips, common_name="Nega") -> tuple[bytes, bytes]:
    """Certificado de servidor firmado por la autoridad para las IP privadas dadas.

    Devuelve (cadena PEM: servidor + autoridad, clave PEM)."""
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    ca_cert, ca_key = ensure()
    key = ec.generate_private_key(ec.SECP256R1())
    now = _now()
    san = [x509.DNSName("localhost")]
    host = (socket.gethostname() or "").strip().lower()
    if host and all(c.isalnum() or c == "-" for c in host):
        san.append(x509.DNSName(host + ".local"))
    for ip in ips or []:
        if _allowed_ip(ip):
            san.append(x509.IPAddress(ipaddress.ip_address(ip)))
    ca_ski = ca_cert.extensions.get_extension_for_class(x509.SubjectKeyIdentifier).value
    cert = (
        x509.CertificateBuilder()
        .subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, common_name)]))
        .issuer_name(ca_cert.subject)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(hours=1))
        .not_valid_after(now + datetime.timedelta(days=LEAF_DAYS))
        .add_extension(x509.SubjectAlternativeName(san), critical=False)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(x509.KeyUsage(
            digital_signature=True, content_commitment=False, key_encipherment=False,
            data_encipherment=False, key_agreement=False, key_cert_sign=False, crl_sign=False,
            encipher_only=False, decipher_only=False), critical=True)
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
        .add_extension(x509.AuthorityKeyIdentifier.from_issuer_subject_key_identifier(ca_ski), critical=False)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(ca_key, hashes.SHA256())
    )
    chain = cert.public_bytes(serialization.Encoding.PEM) + ca_cert.public_bytes(serialization.Encoding.PEM)
    key_pem = key.private_bytes(
        serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
    return chain, key_pem


def leaf_ok(cert_path: Path, ips) -> bool:
    """True si el certificado guardado es de esta autoridad, cubre las IP y no está por caducar."""
    from cryptography import x509
    try:
        certs = x509.load_pem_x509_certificates(Path(cert_path).read_bytes())
        leaf = certs[0]
        ca_cert, _ = ensure()
        if leaf.issuer != ca_cert.subject:
            return False
        leaf.verify_directly_issued_by(ca_cert)
        if leaf.not_valid_after_utc - _now() < datetime.timedelta(days=30):
            return False
        have = {str(i) for i in leaf.extensions.get_extension_for_class(
            x509.SubjectAlternativeName).value.get_values_for_type(x509.IPAddress)}
        want = {str(ipaddress.ip_address(i)) for i in (ips or []) if _allowed_ip(i)}
        return want <= have
    except Exception:
        return False


def ca_der() -> bytes:
    from cryptography.hazmat.primitives import serialization
    cert, _ = ensure()
    return cert.public_bytes(serialization.Encoding.DER)


def mobileconfig() -> bytes:
    """Perfil de iPhone/iPad que instala la autoridad (Ajustes la pide aceptar a mano)."""
    der = ca_der()
    digest = hashlib.sha256(der).hexdigest()
    host = (socket.gethostname() or "PC")[:40]
    # UUID estable por autoridad: reinstalar el perfil sustituye al anterior en vez de duplicarlo
    pid = str(uuid.UUID(digest[:32]))
    cid = str(uuid.UUID(digest[32:64]))
    profile = {
        "PayloadContent": [{
            "PayloadType": "com.apple.security.root",
            "PayloadVersion": 1,
            "PayloadIdentifier": f"app.nega.ca.{digest[:12]}.cert",
            "PayloadUUID": cid,
            "PayloadDisplayName": f"Nega · {host}",
            "PayloadDescription": "Certificado de Nega para tu red de casa.",
            "PayloadCertificateFileName": "nega-ca.cer",
            "PayloadContent": der,
        }],
        "PayloadType": "Configuration",
        "PayloadVersion": 1,
        "PayloadIdentifier": f"app.nega.ca.{digest[:12]}",
        "PayloadUUID": pid,
        "PayloadDisplayName": f"Nega · {host}",
        "PayloadDescription": (
            "Quita el aviso de «sitio no seguro» al abrir Nega desde este móvil. "
            "Solo sirve para direcciones de tu red de casa: no da acceso a ninguna web de Internet."),
        "PayloadOrganization": "Nega",
        "PayloadRemovalDisallowed": False,
    }
    return plistlib.dumps(profile, fmt=plistlib.FMT_XML)
