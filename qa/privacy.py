"""Offline macOS control for the exact Codex executable. Uses an empty home, synthetic thread and loopback OTLP sink."""
import http.server, json, pathlib, queue, subprocess, sys, tempfile, threading, time
from verify_providers import sandbox, stop, verify


class Sink(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.events.add(self.path)
        self.send_response(200)
        self.send_header("content-type", "application/x-protobuf")
        self.end_headers()


def probe(binary, private):
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Sink) as server, tempfile.TemporaryDirectory() as folder:
        server.events = set()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        root = pathlib.Path(folder).resolve()
        base = "http://127.0.0.1:%d" % server.server_port
        cfg = '[analytics]\nenabled = '+('true' if private else 'false')+'\n[otel]\n'
        for key,endpoint in [('exporter','logs'),('trace_exporter','traces'),('metrics_exporter','metrics')]:
            cfg += f'{key} = {{ otlp-http = {{ endpoint = "{base}/v1/{endpoint}", protocol = "binary" }} }}\n'
        (root/'config.toml').write_text(cfg)
        cmd = ["/usr/bin/sandbox-exec", "-p", sandbox(server.server_port, root), str(binary), "app-server"]
        if private:
            for flag in ['analytics.enabled=false','otel.exporter="none"','otel.trace_exporter="none"','otel.metrics_exporter="none"']:
                cmd.extend(['-c',flag])
        env = dict(HOME=str(root),CODEX_HOME=str(root),PATH='/usr/bin:/bin',TMPDIR=str(root),OTEL_METRIC_EXPORT_INTERVAL='1000')
        p=subprocess.Popen(cmd,env=env,cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,start_new_session=True)
        q=queue.Queue()
        def reader():
            for line in p.stdout: q.put(json.loads(line))
            q.put(None)
        threading.Thread(target=reader,daemon=True).start()
        def send(i,m,params):
            msg={'method':m,'params':params}
            if i:msg['id']=i
            p.stdin.write(json.dumps(msg)+'\n')
            p.stdin.flush()
            if i:
                while True:
                    res=q.get(timeout=25)
                    if res is None: raise RuntimeError('Codex stopped')
                    if res.get('id')==i:
                        if 'error' in res:raise RuntimeError(res['error'])
                        return res['result']
        try:
            version=send(1,'initialize',{'clientInfo':{'name':'cadence','version':'0.1.0'}})['userAgent']
            send(None,'initialized',{})
            config=send(2,'config/read',{})['config']
            prefix, sep, _ = version.partition(" ")
            if not sep or not prefix.startswith("cadence/"):
                raise RuntimeError("Unexpected Codex version")
            t=send(3,'thread/start',dict(cwd=str(root),modelProvider='openai',ephemeral=True,sandbox='workspace-write',approvalPolicy='on-request',approvalsReviewer='user'))
            if not (t['modelProvider']=='openai' and t['cwd']==str(root) and t['sandbox']['type']=='workspaceWrite' and not t['sandbox']['writableRoots'] and not t['sandbox']['networkAccess'] and t['approvalPolicy']=='on-request' and t['approvalsReviewer']=='user'):
                raise RuntimeError('Unexpected permissions or session path')
            review=send(4,'thread/start',dict(cwd=str(root),modelProvider='openai',ephemeral=True,sandbox='read-only',approvalPolicy='never',approvalsReviewer='user'))
            if not (review['modelProvider']=='openai' and review['cwd']==str(root) and review['sandbox']['type']=='readOnly' and not review['sandbox']['networkAccess'] and review['approvalPolicy']=='never'):
                raise RuntimeError('Unexpected reviewer permissions')
            time.sleep(2)
            p.stdin.close()
            p.wait(timeout=25)
            if p.returncode:raise RuntimeError('Codex failed')
            events = server.events
            if private and (events or config['analytics']['enabled'] is not False or any(config['otel'][k]!='none' for k in ['exporter','trace_exporter','metrics_exporter'])):raise RuntimeError('Opt-out failed')
            if not private and not {'/v1/logs','/v1/traces','/v1/metrics'} <= set(events):raise RuntimeError('No positive control')
            return prefix.split("/", 1)[1]
        finally:
            stop(p)
            server.shutdown()


def run(binary):
    return [probe(binary, False), probe(binary, True)]


if __name__ == "__main__":
    verify("codex", sys.argv[1], run)
