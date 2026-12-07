"""Autoridad local de Nega: certificados válidos para la red de casa y nada más."""
import datetime
import ipaddress
import plistlib
import tempfile
import unittest
from pathlib import Path

from nega import localca


class LocalCATest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self._old = (localca.DIR, localca.CA_CERT, localca.CA_KEY)
        d = Path(self.tmp.name)
        localca.DIR, localca.CA_CERT, localca.CA_KEY = d, d / "ca.pem", d / "ca.key"

    def tearDown(self):
        localca.DIR, localca.CA_CERT, localca.CA_KEY = self._old
        self.tmp.cleanup()

    def _verify(self, chain_pem, ip):
        from cryptography import x509
        from cryptography.x509.verification import PolicyBuilder, Store
        ca, _ = localca.ensure()
        leaf, *rest = x509.load_pem_x509_certificates(chain_pem)
        v = (PolicyBuilder().store(Store([ca]))
             .time(datetime.datetime.now(datetime.timezone.utc))
             .build_server_verifier(x509.IPAddress(ipaddress.ip_address(ip))))
        return v.verify(leaf, rest)

    def test_leaf_verifies_for_private_ip(self):
        chain, key = localca.issue_leaf(["127.0.0.1", "192.168.1.50"])
        self.assertIn(b"PRIVATE KEY", key)
        self._verify(chain, "192.168.1.50")
        self._verify(chain, "127.0.0.1")
        self.assertTrue(localca.leaf_ok(self._write(chain), ["192.168.1.50"]))
        self.assertFalse(localca.leaf_ok(self._write(chain), ["192.168.1.77"]))

    def test_public_ip_is_never_in_the_leaf(self):
        from cryptography import x509
        chain, _ = localca.issue_leaf(["8.8.8.8", "192.168.1.50"])
        leaf = x509.load_pem_x509_certificates(chain)[0]
        ips = leaf.extensions.get_extension_for_class(x509.SubjectAlternativeName).value.get_values_for_type(x509.IPAddress)
        self.assertNotIn(ipaddress.ip_address("8.8.8.8"), ips)

    def test_name_constraints_block_internet(self):
        """Aunque se firmara un certificado para una web pública, la verificación lo rechaza."""
        from cryptography import x509
        from cryptography.hazmat.primitives import hashes
        from cryptography.hazmat.primitives.asymmetric import ec
        from cryptography.x509.oid import NameOID
        ca, ca_key = localca.ensure()
        k = ec.generate_private_key(ec.SECP256R1())
        now = datetime.datetime.now(datetime.timezone.utc)
        bad = (x509.CertificateBuilder()
               .subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "x")]))
               .issuer_name(ca.subject).public_key(k.public_key())
               .serial_number(x509.random_serial_number())
               .not_valid_before(now - datetime.timedelta(hours=1))
               .not_valid_after(now + datetime.timedelta(days=30))
               .add_extension(x509.SubjectAlternativeName([x509.DNSName("example.com")]), critical=False)
               .add_extension(x509.ExtendedKeyUsage([x509.oid.ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
               .sign(ca_key, hashes.SHA256()))
        from cryptography.x509.verification import PolicyBuilder, Store, VerificationError
        v = PolicyBuilder().store(Store([ca])).time(now).build_server_verifier(x509.DNSName("example.com"))
        with self.assertRaises(VerificationError):
            v.verify(bad, [])

    def test_leaf_validity_fits_apple_limit(self):
        from cryptography import x509
        chain, _ = localca.issue_leaf(["192.168.1.2"])
        leaf = x509.load_pem_x509_certificates(chain)[0]
        self.assertLessEqual((leaf.not_valid_after_utc - leaf.not_valid_before_utc).days, 825)

    def test_mobileconfig_is_a_root_payload(self):
        prof = plistlib.loads(localca.mobileconfig())
        self.assertEqual(prof["PayloadType"], "Configuration")
        self.assertEqual(prof["PayloadContent"][0]["PayloadType"], "com.apple.security.root")
        self.assertEqual(prof["PayloadContent"][0]["PayloadContent"], localca.ca_der())
        self.assertEqual(plistlib.loads(localca.mobileconfig())["PayloadUUID"], prof["PayloadUUID"])

    def test_real_tls_handshake_trusts_only_with_ca(self):
        """El servidor de Nega (tls.py) presenta la cadena y un cliente que confía en la autoridad conecta sin aviso."""
        import socket
        import ssl
        import threading
        from nega import tls
        ctx = tls.ensure_lan_ssl_context(["127.0.0.1"], Path(self.tmp.name) / "certs")
        srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(1)
        port = srv.getsockname()[1]

        def serve():
            c, _ = srv.accept()
            try:
                with ctx.wrap_socket(c, server_side=True) as s:
                    s.recv(1)
            except Exception:
                pass
        th = threading.Thread(target=serve, daemon=True); th.start()
        cli = ssl.create_default_context(cafile=str(localca.CA_CERT))
        with socket.create_connection(("127.0.0.1", port)) as raw:
            with cli.wrap_socket(raw, server_hostname="127.0.0.1") as s:
                s.send(b"x")
        th.join(2); srv.close()
        meta = (Path(self.tmp.name) / "certs" / "lan-meta.json").read_text(encoding="utf-8")
        self.assertIn('"ca": true', meta)

    def _write(self, data):
        p = Path(self.tmp.name) / "leaf.pem"
        p.write_bytes(data)
        return p


if __name__ == "__main__":
    unittest.main()
