import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlparse, parse_qs

todos = {}
nid = [1]
NF = {'error': 'not found'}
J = 'application/json'

def handle(m, path, q, raw):
    p = path.strip('/').split('/')
    if p[0] != 'todos' or len(p) > 2:
        return 404, NF, J
    try:
        b = json.loads(raw) if raw else {}
    except ValueError:
        b = {}
    if not isinstance(b, dict):
        b = {}
    if len(p) == 1:
        if m == 'POST':
            t = b.get('title')
            if not isinstance(t, str) or not t.strip():
                return 400, {'error': 'title required'}, J
            todo = {'id': nid[0], 'title': t, 'done': False}
            todos[nid[0]] = todo
            nid[0] += 1
            return 201, todo, J
        if m == 'GET':
            out = list(todos.values())
            if 'done' in q:
                want = q['done'][0] == 'true'
                out = [t for t in out if t['done'] == want]
            return 200, out, J
        return 404, NF, J
    try:
        i = int(p[1])
    except ValueError:
        return 404, NF, J
    if i not in todos:
        return 404, NF, J
    t = todos[i]
    if m == 'GET':
        return 200, t, J
    if m == 'DELETE':
        del todos[i]
        return 204, None, J
    if m == 'PATCH':
        if 'title' in b:
            if not isinstance(b['title'], str) or not b['title'].strip():
                return 400, {'error': 'title required'}, J
        if 'done' in b and not isinstance(b['done'], bool):
            return 400, {'error': 'done must be boolean'}, J
        t.update({k: b[k] for k in ('title', 'done') if k in b})
        return 200, t, J
    return 404, NF, J


class H(BaseHTTPRequestHandler):
    def _do(self):
        u = urlparse(self.path)
        raw = self.rfile.read(int(self.headers.get('Content-Length') or 0)).decode()
        st, obj, ct = handle(self.command, u.path, parse_qs(u.query), raw)
        data = b'' if obj is None else (obj if isinstance(obj, str) else json.dumps(obj)).encode()
        self.send_response(st)
        self.send_header('Content-Type', ct)
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = _do
    def log_message(self, *a): pass

HTTPServer(('127.0.0.1', int(sys.argv[1])), H).serve_forever()
