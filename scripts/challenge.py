# SPDX-License-Identifier: MPL-2.0
"""Serve synthetic challenges on loopback for one disposable iPhone simulator."""

import http.client
import http.server
import json
import secrets
import sqlite3
import ssl
import subprocess
import tempfile
import threading
import uuid
import xml.etree.ElementTree as ET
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


ORIGIN = "https://127.0.0.1:9443"


def picture(directory, color, fmt, reverse=False):
    ppm, image = directory / "avatar.ppm", directory / ("avatar.jpeg" if fmt == "jpeg" else "avatar.jp2")
    size = 100 if fmt == "jpeg" else 256
    pixels = bytearray(f"P6\n{size} {size}\n255\n".encode())
    for y in range(size):
        for x in range(size):
            stripe = abs(x - (y if reverse else size - 1 - y)) < size // 14
            pixels.extend((255, 255, 255) if stripe else color)
    ppm.write_bytes(pixels)
    subprocess.run(["sips", "-s", "format", "jp2" if fmt == "j2k" else fmt, ppm, "--out", image],
                   check=True, stdout=subprocess.DEVNULL)
    data = image.read_bytes()
    return data.split(b"jp2c", 1)[1] if fmt == "j2k" else data


def region_login(fields, grant, friends):
    fields["token"] = fields["mfa_hash"] = ""
    body = xmlrpc.client.dumps((fields,), methodname="login_to_simulator").encode()
    region = http.client.HTTPConnection("127.0.0.1", 9000, timeout=30)
    try:
        region.request("POST", "/", body, {"Content-Type": "text/xml"})
        document = ET.fromstring(region.getresponse().read())
        result = document.find("./params/param/value/struct")
        additions = {
            "seed_capability": ORIGIN + "/seed",
            "buddy-list": [{"buddy_id": key} for key in friends],
            "mfa_hash": grant,
        }
        for member in list(result):
            if member.findtext("name") in additions:
                result.remove(member)
        values = xmlrpc.client.dumps((additions,), methodresponse=True)
        result.extend(ET.fromstring(values).find("./params/param/value/struct"))
        return ET.tostring(document)
    finally:
        region.close()


class Challenge(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if not self.server.trusted:
            self.send_error(403)
            return
        if self.path in ("/show-names", "/show-pictures"):
            if self.path == "/show-names":
                self.server.show_names.set()
            else:
                self.server.show.set()
            self.send_response(204)
            self.end_headers()
            return
        if self.path.startswith("/cap/profile/"):
            avatar = self.path.removeprefix("/cap/profile/")
            if avatar not in self.server.friends or self.headers.get("Accept") != "application/llsd+xml":
                raise ValueError("Unexpected profile request")
            image = self.server.images.get(avatar, uuid.UUID(int=0))
            self.respond((
                f"<llsd><map><key>id</key><uuid>{avatar}</uuid>"
                f"<key>sl_image_id</key><uuid>{image}</uuid></map></llsd>"
            ).encode(), "application/llsd+xml")
            return
        if self.path.endswith("/100x100.jpg"):
            image = self.path.split("/")[1]
            if self.path != f"/{image}/100x100.jpg" or self.headers.get("Accept") != "image/jpeg":
                raise ValueError("Unexpected thumbnail request")
            self.respond(self.server.thumbnails[image], "image/jpeg")
            self.server.downloaded.add(image)
            return
        if self.path.startswith("/texture?texture_id="):
            key = self.path.split("=", 1)[1]
            if self.headers.get("Accept") != "image/x-j2c" or key not in self.server.friends:
                raise ValueError("Unexpected asset request")
            data = self.server.pictures.get(key)
            if data is None:
                self.server.missing = True
                self.send_error(404)
                return
            self.server.loading.set()
            if not self.server.show.wait(timeout=8):
                raise TimeoutError("Picture release")
            self.respond(data, "image/x-j2c")
            self.server.sent.add(key)
            return
        if self.path.startswith("/names?"):
            if not self.server.show_names.wait(timeout=15) or not self.server.loading.wait(timeout=15):
                raise TimeoutError("Expected visible friends and a pending texture before name resolution")
            rows = "".join(
                f"<map><key>id</key><uuid>{key}</uuid><key>username</key><string>unused</string>"
                f"<key>display_name</key><string>{name}</string></map>"
                for key, name in self.server.friends.items() if name and key in self.path
            )
            self.respond(f"<llsd><map><key>agents</key><array>{rows}</array></map></llsd>".encode())
            return
        if self.path == "/end-session" and self.server.answers in range(6, 11):
            self.server.unavailable = self.server.answers in (7, 8)
            self.server.end_session()
            self.send_response(204)
            self.end_headers()
            return
        if self.path in ("/unavailable", "/hold-login", "/release-login", "/lock-history", "/unlock-history"):
            if self.path in ("/unavailable", "/hold-login"):
                self.server.unavailable = True
                if self.path == "/hold-login":
                    self.server.released.clear()
            elif self.path == "/release-login":
                self.server.released.set()
            elif self.path == "/lock-history":
                self.server.lock_history()
            else:
                self.server.history.close()
            self.send_response(204)
            self.end_headers()
            return
        if self.path != "/pause-region" or self.server.answers != 4:
            self.send_error(404)
            return
        subprocess.run(["docker", "pause", self.server.region], check=True)
        self.server.paused = self.server.unavailable = True
        self.send_response(204)
        self.end_headers()

    def do_POST(self):
        if self.server.trusted and self.path == "/seed":
            request = self.rfile.read(int(self.headers["Content-Length"]))
            if self.server.modern and b"AgentProfile" in request:
                self.respond(f"<llsd><map><key>AgentProfile</key><uri>{ORIGIN}/cap/profile</uri></map></llsd>".encode())
                return
            key, path = ("GetTexture", "texture") if b"GetTexture" in request else ("GetDisplayNames", "names")
            self.respond(f"<llsd><map><key>{key}</key><string>{ORIGIN}/{path}</string></map></llsd>".encode())
            return
        self.server.requests += 1
        if not self.server.trusted:
            self.send_error(403)
            return
        body = self.rfile.read(int(self.headers["Content-Length"]))
        (fields,), method = xmlrpc.client.loads(body)
        if method != "login_to_simulator" or fields["first"] not in ("Ada", "Bea"):
            raise ValueError("Unexpected login")
        token = fields.pop("token")
        remembered = fields.pop("mfa_hash")
        if fields["first"] == "Bea":
            if token or remembered or not self.server.expected_grant:
                raise ValueError("Unexpected switch")
            self.server.events.append("switch")
            self.refuse("key")
            return
        if remembered != self.server.expected_grant:
            raise ValueError("Unexpected device trust")
        if not token and self.server.unavailable:
            self.server.unavailable = False
            if not self.server.released.wait(timeout=30):
                raise TimeoutError("Login release")
            self.server.events.append("unavailable")
            self.send_error(503)
            return
        self.server.expected_grant = ""
        if not token:
            if remembered and self.server.answers == 7 and self.server.events.count("reuse") < 2:
                self.server.events.append("reuse")
                self.server.expected_grant = remembered
                self.server.modern = True
                roster = self.server.friends.keys() - {self.server.recent}
                self.respond(region_login(fields, secrets.token_hex(24), roster))
                return
            if self.server.paused:
                self.server.resume()
                self.server.reconnected = True
            self.server.initial = fields
            self.server.events.append("challenge")
            reason = "mfa_challenge"
        else:
            if token != "0" * 6 or fields != self.server.initial:
                raise ValueError("Unexpected challenge answer")
            self.server.initial = None
            self.server.answers += 1
            if self.server.answers == 5:
                # The reader timed out while the simulator clock was stopped. Wait for
                # removal before the manual retry, even on regions with longer timeouts.
                self.server.end_session()
                self.server.check_removals(self.server.region, "Ada", 2)
            if self.server.answers in (1, 5):
                self.server.events.append("reject")
                reason = "key"
            elif self.server.answers == 2:
                self.server.events.append("repeat")
                reason = "mfa_challenge"
            else:
                self.server.events.append("accept")
                grant = secrets.token_hex(24)
                if self.server.answers in (4, 7):
                    self.server.expected_grant = grant
                self.respond(region_login(fields, grant, self.server.friends))
                return
        self.refuse(reason)

    def refuse(self, reason):
        result = {"login": "false", "reason": reason}
        self.respond(xmlrpc.client.dumps((result,), methodresponse=True).encode())

    def respond(self, data, content_type="text/xml"):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class Server(http.server.ThreadingHTTPServer):
    def __init__(self, tls, trusted, region):
        super().__init__(("127.0.0.1", 9443), Challenge)
        self.region = region
        self.paused = self.reconnected = False
        self.tls = tls
        self.trusted = trusted
        self.connections = self.requests = self.answers = 0
        self.events = []
        self.unavailable = False
        self.released = threading.Event()
        self.released.set()
        self.expected_grant = ""
        self.failed = False

    def end_session(self):
        subprocess.run(["docker", "exec", "-i", self.region, "sh", "-c",
                        "cat > /proc/1/fd/0"], input=b"kick user Ada Resident\n", check=True)

    def lock_history(self):
        containers = Path.home() / "Library/Developer/CoreSimulator/Devices" / self.device / "data/Containers/Data"
        file, = containers.glob("Application/*/Library/Application Support/DirectMessages/proofTLS-*.sqlite")
        self.history = sqlite3.connect(file, isolation_level=None, check_same_thread=False)
        self.history.execute("BEGIN IMMEDIATE")

    def resume(self):
        if self.paused:
            subprocess.run(["docker", "unpause", self.region], check=True)
            self.paused = False

    def get_request(self):
        raw, address = super().get_request()
        self.connections += 1
        raw.settimeout(30)
        return self.tls.wrap_socket(raw, server_side=True), address

    def handle_error(self, request, client_address):
        self.failed = True


def walkthrough(device, directory, password, run_ui, region, check_removals, peers):
    devices = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devices", "booted", "-j"]))
    booted = [d["udid"] for group in devices["devices"].values() for d in group]
    if booted != [device] or (directory / "device").read_text().strip() != device:
        raise ValueError("Use the single disposable simulator recorded by the walkthrough.")
    with tempfile.TemporaryDirectory() as folder:
        invalid, valid = certificates(Path(folder), device)
        missing, first, second = sorted(peers)
        images = {key: str(uuid.uuid4()) for key in (first, second, missing)}
        thumbnails = {
            images[first]: picture(Path(folder), (255, 80, 10), "jpeg"),
            images[second]: picture(Path(folder), (0, 195, 224), "jpeg", reverse=True),
            images[missing]: b"\xff\xd8\xffinvalid",
        }
        pictures = {first: picture(Path(folder), (255, 80, 10), "jp2"),
                    second: picture(Path(folder), (0, 195, 224), "j2k", reverse=True)}
    for tls, test, bundle in [(invalid, "testWrongCertificate", "Certificate"),
                              (valid, "testChallenge", "Challenge")]:
        with Server(tls, tls is valid, region) as server:
            server.check_removals = check_removals
            server.device = device
            server.friends = {first: "Bea Sea", second: "Bea Sea", missing: "Zoë Moon", str(uuid.uuid4()): None}
            server.pictures = pictures
            server.recent = first
            server.modern = False
            server.images = images
            server.thumbnails = thumbnails
            server.downloaded = set()
            server.show_names = threading.Event()
            server.loading = threading.Event()
            server.show = threading.Event()
            server.sent = set()
            server.missing = False
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                run_ui(device, directory, "VerificationTests/" + test, bundle,
                       "COVE_MFA_PASSWORD", password)
            finally:
                server.shutdown()
                worker.join()
                server.resume()
            assert server.connections and not server.failed
            if tls is invalid:
                assert server.requests == 0
                print("Wrong certificate refused before HTTP", flush=True)
            else:
                expected = ["challenge", "challenge", "reject", "challenge", "repeat",
                            "challenge", "accept", "challenge", "accept",
                            "unavailable", "challenge", "unavailable", "challenge", "reject",
                            "unavailable", "challenge", "accept", "challenge", "accept", "unavailable", "reuse", "switch", "reuse",
                            "challenge", "challenge", "challenge", "accept",
                            "unavailable", "challenge", "unavailable", "challenge", "accept",
                            "challenge", "unavailable", "challenge", "accept",
                            "unavailable", "challenge", "accept"]
                assert server.show.is_set() and server.sent == set(pictures) and server.missing
                assert server.downloaded == set(thumbnails)
                assert server.reconnected
                assert server.events == expected and server.requests == len(expected), server.events
                print("HTTPS requests:", *server.events, flush=True)
