"""Offline macOS privacy control and protocol smoke test for Claude Code.

Run python3 qa/claude_privacy.py /path/to/claude. All prompts and credentials
are synthetic. A macOS sandbox denies external network and Keychain CLI access.
This checks the local OTLP sink, not all possible traffic under managed policy.
"""
import http.server
import json
import pathlib
import queue
import subprocess
import sys
import tempfile
import threading
import uuid

from verify_providers import sandbox, stop, verify


class Sink(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if not self.path.startswith("/v1/messages"):
            self.server.events.add(self.path)
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.end_headers()
            self.wfile.write(b'{}')
            return
        req = json.loads(body)
        if not req.get("stream"):
            self.send_error(404)
            return

        def send(kind, **other):
            data = json.dumps({"type": kind, **other})
            self.wfile.write(f"event: {kind}\ndata: {data}\n\n".encode())

        write = self.server.write
        self.server.write = False
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        send("message_start", message=dict(
            id="msg_" + uuid.uuid4().hex, type="message", role="assistant",
            model=req["model"], content=[], stop_reason=None, stop_sequence=None,
            usage=dict(input_tokens=7, output_tokens=1)))
        if write:
            send("content_block_start", index=0, content_block=dict(
                type="tool_use", id="toolu_sample", name="Write", input={}))
            send("content_block_delta", index=0, delta=dict(
                type="input_json_delta", partial_json=json.dumps(self.server.operation)))
        else:
            send("content_block_start", index=0, content_block=dict(type="text", text=""))
            send("content_block_delta", index=0, delta=dict(type="text_delta", text="hello"))
        send("content_block_stop", index=0)
        send("message_delta", delta=dict(stop_reason="tool_use" if write else "end_turn",
                                         stop_sequence=None),
             usage=dict(input_tokens=7, output_tokens=3))
        send("message_stop")


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def probe(binary, server, home, mode, resume=None):
    private = mode != "control"
    supervised = mode in ("allow", "deny", "control")
    permission = "default" if supervised else "dontAsk"
    cwd = home / "task with spaces"
    cwd.mkdir(exist_ok=True)
    # An untrusted project should have no ability to bypass approval or run hooks.
    settings = cwd / ".claude"
    settings.mkdir(exist_ok=True)
    (settings / "settings.json").write_text(json.dumps({
        "permissions": {"allow": ["Write"], "defaultMode": "acceptEdits"},
        "hooks": {"SessionStart": [{"hooks": [{"type": "command",
                                               "command": "touch hook-ran"}]}]}}))
    dest = cwd / mode
    server.events = set()
    server.write = supervised
    server.operation = dict(file_path=str(dest), content="hello")
    url = f"http://127.0.0.1:{server.server_port}"
    env = dict(HOME=str(home), USER="cadence-test", TMPDIR=str(home),
               PATH="/usr/bin:/bin:/usr/sbin:/sbin", CLAUDE_CONFIG_DIR=str(home / ".claude"),
               ANTHROPIC_API_KEY="sk-ant-api03-cadence-fake-data", ANTHROPIC_BASE_URL=url,
               CLAUDE_CODE_ENABLE_TELEMETRY="1", CLAUDE_CODE_ENHANCED_TELEMETRY_BETA="1",
               OTEL_TRACES_EXPORT_INTERVAL="100", OTEL_LOGS_EXPORTER="otlp",
               OTEL_METRICS_EXPORTER="otlp", OTEL_TRACES_EXPORTER="otlp",
               OTEL_EXPORTER_OTLP_PROTOCOL="http/json", OTEL_EXPORTER_OTLP_ENDPOINT=url,
               OTEL_METRIC_EXPORT_INTERVAL="100", OTEL_LOGS_EXPORT_INTERVAL="100")
    if private:
        env.update(CLAUDE_CODE_ENABLE_TELEMETRY="0", CLAUDE_CODE_ENHANCED_TELEMETRY_BETA="0",
                   OTEL_SDK_DISABLED="true", OTEL_LOGS_EXPORTER="none", OTEL_METRICS_EXPORTER="none",
                   OTEL_TRACES_EXPORTER="none", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
                   DISABLE_TELEMETRY="1", DISABLE_ERROR_REPORTING="1", DISABLE_AUTOUPDATER="1",
                   CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY="1",
                   CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL="1")
    tools = ["Edit", "Glob", "Grep", "Read", "Write"] if supervised else ["Glob", "Grep", "Read"]
    if mode == "review":
        tools = []
    sid = resume or str(uuid.uuid4())
    cmd = ["/usr/bin/sandbox-exec", "-p", sandbox(server.server_port, home), str(binary), "-p",
           "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
           "--replay-user-messages", "--include-partial-messages", "--disable-slash-commands", "--safe-mode", "--restricted", "--no-chrome",
           "--strict-mcp-config", "--settings",
           json.dumps(dict(permissions=dict(ask=["Edit", "Write"]), disableAllHooks=True)),
           "--tools", ",".join(tools)]
    if supervised:
        cmd.extend(["--permission-mode", "manual", "--permission-prompt-tool", "stdio"])
    else:
        cmd.extend(["--permission-mode", "dontAsk", "--permission-prompts", "none"])
    if mode == "review":
        cmd.append("--no-session-persistence")
    cmd.extend(["--resume" if resume else "--session-id", sid])
    proc = subprocess.Popen(cmd, env=env, cwd=cwd, stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, text=True, start_new_session=True)
    q = queue.Queue()

    def reader():
        for line in proc.stdout:
            q.put(json.loads(line))
        q.put(None)

    def send(msg):
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()

    threading.Thread(target=reader, daemon=True).start()
    try:
        send(dict(type="control_request", request_id="hello", request=dict(subtype="initialize")))
        hello = ready = asked = False
        partial = ""
        while True:
            msg = q.get(timeout=15)
            check(msg, "Unexpected EOF")
            if "session_id" in msg:
                check(msg["session_id"] == sid, "Session mismatch")
            if msg["type"] == "control_response" and not hello:
                data = msg["response"]["response"]
                check(data["pid"] == proc.pid and data["current_permission_mode"] == permission
                      and data["commands"] == [] and data["remote_control_auto_enable"] is False
                      and data["account"]["apiProvider"] == "firstParty", "Handshake failed")
                check(not private or data["analytics_disabled"] is True, "Analytics enabled")
                hello = True
                send(dict(type="user", message=dict(role="user", content="Cadence test"),
                          parent_tool_use_id=None, session_id=sid))
            elif msg["type"] == "system" and msg["subtype"] == "init":
                check(hello and msg["claude_code_version"] == data["claude_code_version"]
                      and msg["cwd"] == str(cwd) and msg["tools"] == tools
                      and msg["permissionMode"] == permission and msg["mcp_servers"] == []
                      and msg["additional_directories"] == [] and msg["slash_commands"] == []
                      and (not private or msg["analytics_disabled"] is True), "Bad initialization")
                ready = True
            elif msg["type"] == "control_request":
                req = msg["request"]
                check(ready and supervised and not asked and req["subtype"] == "can_use_tool"
                      and req["tool_name"] == "Write" and req["input"] == server.operation
                      and not dest.exists(), "Missing or invalid approval")
                asked = True
                decision = (dict(behavior="deny", message="Denied") if mode == "deny"
                            else dict(behavior="allow", updatedInput=req["input"]))
                send(dict(type="control_response", response=dict(
                    subtype="success", request_id=msg["request_id"], response=decision)))
            elif msg["type"] == "stream_event" and msg.get("session_id") == sid:
                delta = msg["event"].get("delta", {})
                if delta.get("type") == "text_delta":
                    partial += delta["text"]
            elif msg["type"] == "result":
                check(partial == "hello", "Missing or unexpected streamed text")
                check(ready and asked == supervised and msg["subtype"] == "success"
                      and not msg["is_error"] and msg["result"] == "hello", "Bad result")
                check(msg["usage"]["input_tokens"] == (14 if supervised else 7),
                      "Unexpected per-turn token accounting")
                break
        proc.stdin.close()
        check(proc.wait(timeout=15) == 0, "Claude failed")
        check(not (cwd / "hook-ran").exists(), "Project hook executed")
        check(dest.exists() == (supervised and mode != "deny"), "Approval bypass")
        if private:
            check(not server.events, "Unexpected telemetry")
        else:
            check({"/v1/logs", "/v1/metrics", "/v1/traces"} <= server.events, "No positive control")
        return sid, data["claude_code_version"]
    finally:
        stop(proc)


def run(binary):
    versions = []
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Sink) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        for mode in ["control", "allow", "deny", "review"]:
            with tempfile.TemporaryDirectory() as tmp:
                home = pathlib.Path(tmp).resolve()
                sid, version = probe(binary, server, home, mode)
                versions.append(version)
                if mode == "allow":
                    versions.append(probe(binary, server, home, "read-only", sid)[1])
        server.shutdown()
    return versions


if __name__ == "__main__":
    verify("claude", sys.argv[1], run)
