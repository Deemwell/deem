import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlparse, parse_qs

store = {}
NF = {'error': 'not found'}
J = 'application/json'

def handle(m, path, q, raw):
    p = path.strip('/').split('/')
    if p[0] != 'kv' or len(p) > 2:
        return 404, NF, J
    if len(p) == 1:
        if m == 'GET':
            return 200, {'keys': sorted(store), 'count': len(store)}, J
        return 404, NF, J
    k = p[1]
    if m == 'PUT':
        try:
            b = json.loads(raw)
        except ValueError:
            b = None
        if not isinstance(b, dict) or 'value' not in b:
            return 400, {'error': 'bad request'}, J
        new = k not in store
        store[k] = b['value']
        return (201 if new else 200), {'key': k, 'value': b['value']}, J
    if k not in store:
        return 404, NF, J
    if m == 'GET':
        return 200, {'key': k, 'value': store[k]}, J
    if m == 'DELETE':
        del store[k]
        return 204, None, J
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
