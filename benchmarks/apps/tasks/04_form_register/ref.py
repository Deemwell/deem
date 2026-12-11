import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlparse, parse_qs

FORM = """<html><body><form method="post" action="/register">
<input name="name"><input name="email"><input name="age"><button type="submit">Register</button>
</form></body></html>"""
users = []
J = 'application/json'

def handle(m, path, q, raw):
    if m == 'GET' and path == '/form':
        return 200, FORM, 'text/html'
    if m == 'POST' and path == '/register':
        f = {k: v[0].strip() for k, v in parse_qs(raw, keep_blank_values=True).items()}
        err = {}
        for k in ('name', 'email', 'age'):
            if not f.get(k):
                err[k] = 'required'
        e = f.get('email')
        if e and 'email' not in err:
            loc, at, dom = e.partition('@')
            head, dot, tail = dom.rpartition('.')
            if not loc or not at or '@' in dom or not dot or not head or not tail:
                err['email'] = 'invalid'
        a = f.get('age')
        if a and 'age' not in err:
            if not (a.isascii() and a.isdigit()):
                err['age'] = 'invalid'
            elif not 18 <= int(a) <= 120:
                err['age'] = 'out of range'
        if err:
            return 422, {'errors': err}, J
        if any(u['email'].lower() == e.lower() for u in users):
            return 409, {'errors': {'email': 'taken'}}, J
        u = {'id': len(users) + 1, 'name': f['name'], 'email': e, 'age': int(a)}
        users.append(u)
        return 201, u, J
    if m == 'GET' and path == '/users':
        return 200, users, J
    if m == 'GET' and path.startswith('/users/') and path[7:].isdigit() and 0 < int(path[7:]) <= len(users):
        return 200, users[int(path[7:]) - 1], J
    return 404, {'error': 'not found'}, J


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
