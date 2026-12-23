# SPDX-License-Identifier: MPL-2.0
"""Serve synthetic challenges on loopback for one disposable iPhone simulator."""

import http.client
import http.server
import json
import ssl
import subprocess
import tempfile
import threading
import xmlrpc.client
from pathlib import Path


def openssl(directory, *args):
    subprocess.run(["openssl", *args], cwd=directory, stderr=subprocess.DEVNULL, check=True)


def certificates(directory, device):
    (directory / "root.cnf").write_text(
        "[req]\ndistinguished_name=dn\nx509_extensions=ca\n[dn]\n[ca]\n"
        "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n"
    )
    openssl(directory, "req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048",
            "-sha256", "-days", "1", "-config", "root.cnf", "-subj", "/CN=Cove disposable CA",
            "-keyout", "ca.key", "-out", "ca.pem")
    openssl(directory, "x509", "-in", "ca.pem", "-outform", "der", "-out", "ca.der")
    subprocess.run(["xcrun", "simctl", "keychain", device, "add-root-cert", directory / "ca.der"],
                   check=True)
    for serial, address in enumerate(("127.0.0.2", "127.0.0.1"), 1):
        (directory / "leaf.cnf").write_text(
            "basicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n"
            f"subjectAltName=IP:{address}\n"
        )
        openssl(directory, "req", "-new", "-nodes", "-newkey", "rsa:2048",
                "-subj", f"/CN={address}", "-keyout", "leaf.key", "-out", "leaf.csr")
        openssl(directory, "x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem",
                "-CAkey", "ca.key", "-set_serial", str(serial), "-days", "1", "-sha256",
                "-extfile", "leaf.cnf", "-out", "leaf.pem")
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(directory / "leaf.pem", directory / "leaf.key")
        yield tls


def region_login(fields):
    fields["token"] = ""
    body = xmlrpc.client.dumps((fields,), methodname="login_to_simulator").encode()
    region = http.client.HTTPConnection("127.0.0.1", 9000, timeout=30)
    try:
        region.request("POST", "/", body, {"Content-Type": "text/xml"})
        return region.getresponse().read()
    finally:
        region.close()


class Challenge(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        self.server.requests += 1
        if not self.server.trusted:
            self.send_error(403)
            return
        body = self.rfile.read(int(self.headers["Content-Length"]))
        (fields,), method = xmlrpc.client.loads(body)
        if method != "login_to_simulator" or fields["first"] != "Ada":
            raise ValueError("Unexpected login")
        token = fields.pop("token")
        if not token:
            self.server.initial = fields
            self.server.events.append("challenge")
            reason = "mfa_challenge"
        else:
            if token != "0" * 6 or fields != self.server.initial:
                raise ValueError("Unexpected challenge answer")
            self.server.initial = None
            self.server.answers += 1
            if self.server.answers in (1, 5):
                self.server.events.append("reject")
                reason = "key"
            elif self.server.answers == 2:
                self.server.events.append("repeat")
                reason = "mfa_challenge"
            else:
                self.server.events.append("accept")
                self.respond(region_login(fields))
                return
        result = {"login": "false", "reason": reason}
        self.respond(xmlrpc.client.dumps((result,), methodresponse=True).encode())

    def respond(self, data):
        self.send_response(200)
        self.send_header("Content-Type", "text/xml")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class Server(http.server.HTTPServer):
    def __init__(self, tls, trusted):
        super().__init__(("127.0.0.1", 9443), Challenge)
        self.tls = tls
        self.trusted = trusted
        self.connections = self.requests = self.answers = 0
        self.events = []
        self.failed = False

    def get_request(self):
        raw, address = super().get_request()
        self.connections += 1
        raw.settimeout(30)
        return self.tls.wrap_socket(raw, server_side=True), address

    def handle_error(self, request, client_address):
        self.failed = True


def walkthrough(device, directory, password, run_ui):
    devices = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devices", "booted", "-j"]))
    booted = [d["udid"] for group in devices["devices"].values() for d in group]
    if booted != [device] or (directory / "device").read_text().strip() != device:
        raise ValueError("Use the single disposable simulator recorded by the walkthrough.")
    with tempfile.TemporaryDirectory() as folder:
        invalid, valid = certificates(Path(folder), device)
    for tls, test, bundle in [(invalid, "testWrongCertificate", "Certificate"),
                              (valid, "testChallenge", "Challenge")]:
        with Server(tls, tls is valid) as server:
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                run_ui(device, directory, "VerificationTests/" + test, bundle,
                       "COVE_MFA_PASSWORD", password)
            finally:
                server.shutdown()
                worker.join()
            assert server.connections and not server.failed
            if tls is invalid:
                assert server.requests == 0
                print("Wrong certificate refused before HTTP", flush=True)
            else:
                expected = ["challenge", "challenge", "challenge", "reject", "challenge", "repeat",
                            "challenge", "accept", "challenge", "accept",
                            "challenge", "reject", "challenge", "accept"]
                assert server.events == expected and server.requests == len(expected), server.events
                print("HTTPS requests:", *server.events, flush=True)
