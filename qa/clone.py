"""Run one Cadence clone test with an isolated Git home and optional HTTPS fixture."""
import functools
import http.server
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading


class Fixture(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def run(root, binary, test, mode):
    env = dict(HOME=str(root), XDG_CONFIG_HOME=str(root), TMPDIR=str(root),
               PATH="/usr/bin:/bin:/usr/sbin:/sbin")
    config = root / ".gitconfig"
    config.write_text(
        "[credential]\n helper =\n interactive = false\n"
        "[core]\n askPass = /usr/bin/false\n hooksPath = /dev/null\n"
        "[http]\n followRedirects = false\n lowSpeedLimit = 1\n lowSpeedTime = 15\n"
    )

    def invoke(*args):
        subprocess.run(args, env=env, cwd=root, check=True, stdin=subprocess.DEVNULL,
                       timeout=60)

    def check(port):
        env["CADENCE_CLONE_TEST_PORT"] = str(port)
        invoke(binary, "--exact", test, "--include-ignored", "--nocapture")

    if mode == "live":
        check(0)
        return

    # Only the disposable repository is served, never the home or TLS key.
    public = root / "www"
    public.mkdir()
    repo = root / "source"
    invoke("/usr/bin/git", "init", "-q", "-b", "main", "--separate-git-dir",
           str(public / "fixture.git"), str(repo))
    (repo / "README.md").write_text("Cadence clone fixture\n")
    git = ["/usr/bin/git", "-C", str(repo)]
    invoke(*git, "add", "README.md")
    invoke(*git, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
           "commit", "-qm", "fixture", "--no-gpg-sign")
    invoke(*git, "update-server-info")

    key, cert = root / "key.pem", root / "cert.pem"
    invoke("/usr/bin/openssl", "req", "-newkey", "rsa:2048", "-x509", "-nodes",
           "-days", "1", "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
           "-keyout", str(key), "-out", str(cert))
    with config.open("a") as stream:
        stream.write(f" sslCAInfo = {cert}\n")
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    handler = functools.partial(Fixture, directory=str(public))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            check(server.server_port)
        finally:
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        run(Path(folder).resolve(), *sys.argv[1:])
