import http.server
import json
import pathlib
import sys

out = pathlib.Path(sys.argv[1])
class Receiver(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path not in ("/v1/metrics", "/v1/traces"):
            self.send_error(404)
            return
        size = int(self.headers.get("Content-Length", "0"))
        if not 0 < size < 1048576:
            self.send_error(413)
            return
        data = json.loads(self.rfile.read(size))
        (out / (self.path.rsplit("/", 1)[1] + ".json")).write_text(json.dumps({
            "traceparent": self.headers.get("traceparent"), "body": data
        }))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"{}")
    def log_message(self, *_):
        pass
http.server.HTTPServer(("127.0.0.1", 14318), Receiver).serve_forever()
