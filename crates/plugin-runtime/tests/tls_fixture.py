"""Ephemeral loopback TLS fixture. No external network or credentials."""
import hashlib
import hmac
import http.server
import json
import pathlib
import ssl
import sys
import time
import uuid

root = pathlib.Path(sys.argv[1])
secret = b"fixture-only-secret-0123456789abcdef"

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if "/manifests/sha256:" in self.path:
            body = (root / "manifest").read_bytes()
        elif "/blobs/sha256:" in self.path:
            body = (root / "catalog").read_bytes()
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        with (root / "requests").open("a") as log:
            log.write("request\n")
        try:
            length = int(self.headers["Content-Length"])
            if self.path != "/hook" or not 0 < length < 65536:
                raise ValueError()
            body = self.rfile.read(length)
            stamp = self.headers["X-FusionPanel-Timestamp"]
            delivery = self.headers["X-FusionPanel-Delivery"]
            uuid.UUID(delivery)
            if abs(time.time() - int(stamp)) > 120:
                raise ValueError()
            signed = f"{stamp}.{delivery}.".encode() + body
            expected = hmac.new(secret, signed, hashlib.sha256).hexdigest()
            if not hmac.compare_digest(expected, self.headers["X-FusionPanel-Signature"]):
                raise ValueError()
            if json.loads(body)["delivery_id"] != delivery:
                raise ValueError()
        except (ValueError, KeyError, TypeError):
            self.send_error(401)
            return
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *_):
        pass

server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(root / "cert.pem", root / "key.pem")
server.socket = context.wrap_socket(server.socket, server_side=True)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
