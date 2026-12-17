#!/usr/bin/env python3
"""Real loopback HTTPS Git server and static image fixture for hosted Podman."""
import http.server
import os
import pathlib
import socket
import ssl
import subprocess
import tempfile
import threading
import urllib.parse

def main():
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise SystemExit("Hosted runner required")
    scratch = pathlib.Path("/tmp") / f"p43-{os.environ['GITHUB_RUN_ID']}-{os.environ['GITHUB_RUN_ATTEMPT']}"
    if not scratch.is_dir() or scratch.is_symlink() or scratch.stat().st_uid != os.getuid():
        raise SystemExit("Private scratch missing")
    with tempfile.TemporaryDirectory(prefix="fp-s43-git-", dir=os.environ["RUNNER_TEMP"]) as temp:
        base = pathlib.Path(temp)
        source = base / "source"
        source.mkdir()
        (source / "Containerfile").write_text('FROM scratch\nCOPY service /service\nENTRYPOINT ["/service"]\n')
        (source / "service.c").write_text(r"""
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
int main(void) {
    int s = socket(AF_INET, SOCK_STREAM, 0), one = 1;
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET; a.sin_addr.s_addr = htonl(INADDR_ANY); a.sin_port = htons(8080);
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (s < 0 || bind(s, (struct sockaddr *)&a, sizeof(a)) || listen(s, 8)) return 1;
    for (;;) {
        int c = accept(s, 0, 0);
        if (c < 0) continue;
        char buf[1024]; (void)read(c, buf, sizeof(buf));
        const char response[] = "HTTP/1.0 200 OK\r\nContent-Length: 14\r\n\r\npodman-preview";
        (void)write(c, response, sizeof(response)-1); close(c);
    }
}
""")
        def run(*args, **kwargs):
            return subprocess.run(args, check=True, **kwargs)
        run("cc", "-static", "-Os", "-s", "-o", str(source / "service"), str(source / "service.c"), timeout=60)
        (source / "service.c").unlink()
        run("git", "init", "-q", str(source))
        run("git", "-C", str(source), "add", ".")
        run("git", "-C", str(source), "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "-qm", "fixture")
        revision = run("git", "-C", str(source), "rev-parse", "HEAD", capture_output=True, text=True).stdout.strip()
        run("git", "clone", "-q", "--bare", str(source), str(base / "fixture.git"))
        cert, key = base / "cert.pem", base / "key.pem"
        run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
            "-keyout", str(key), "-out", str(cert), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass
            def handle_git(self):
                url = urllib.parse.urlsplit(self.path)
                if not url.path.startswith("/fixture.git/"):
                    self.send_error(404)
                    return
                size = int(self.headers.get("Content-Length", "0"))
                if size > 1_048_576:
                    self.send_error(413)
                    return
                env = os.environ.copy()
                env.update(GIT_PROJECT_ROOT=str(base), GIT_HTTP_EXPORT_ALL="1",
                           PATH_INFO=url.path, QUERY_STRING=url.query, REQUEST_METHOD=self.command,
                           CONTENT_TYPE=self.headers.get("Content-Type", ""), CONTENT_LENGTH=str(size),
                           REMOTE_ADDR="127.0.0.1", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
                p = subprocess.run(["git", "http-backend"], input=self.rfile.read(size),
                                   capture_output=True, env=env, timeout=30, check=True)
                head, body = p.stdout.split(b"\r\n\r\n", 1)
                headers = [line.decode().split(":", 1) for line in head.split(b"\r\n")]
                status = next((int(v.strip().split()[0]) for k, v in headers if k.lower() == "status"), 200)
                self.send_response(status)
                for k, v in headers:
                    if k.lower() not in ("status", "content-length"):
                        self.send_header(k, v.strip())
                # Git's GnuTLS client requires a complete response body.
                # Python's HTTP server closes TLS without a close_notify.
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            do_GET = handle_git
            do_POST = handle_git

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        with socket.socket() as port:
            port.bind(("127.0.0.1", 0))
            preview_port = port.getsockname()[1]
        env = os.environ.copy()
        env.update(FP_S43_SCRATCH=str(scratch), FP_S43_GIT_URL=f"https://127.0.0.1:{server.server_port}/fixture.git",
                   FP_S43_REVISION=revision, FP_S43_CA=str(cert), FP_S43_PORT=str(preview_port))
        try:
            # Verify the HTTPS Git fixture independently before invoking the driver.
            git_env = os.environ.copy()
            git_env.update(GIT_SSL_CAINFO=str(cert), GIT_CONFIG_NOSYSTEM="1",
                           GIT_CONFIG_GLOBAL="/dev/null", GIT_TERMINAL_PROMPT="0")
            probe = base / "probe"
            run("git", "init", "-q", str(probe), env=git_env, timeout=30)
            run("git", "-C", str(probe), "-c", "http.followRedirects=false", "-c",
                "protocol.file.allow=never", "fetch", "--depth=1", "--",
                env["FP_S43_GIT_URL"], revision, env=git_env, timeout=60)
            if os.environ.get("FP_S43_WEBHOOK_LIVE") == "1":
                subprocess.run(["node", "tests/qualification/sprint43/preview-fixture/webhook-live.mjs"],
                               env=env, check=True, timeout=720)
            else:
                subprocess.run(["cargo", "test", "--locked", "--manifest-path", "crates/agent/Cargo.toml",
                                "--lib", "podman_host::tests::hosted_git_preview_lifecycle", "--",
                                "--ignored", "--exact", "--nocapture"], env=env, check=True, timeout=480)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)

if __name__ == "__main__":
    main()
