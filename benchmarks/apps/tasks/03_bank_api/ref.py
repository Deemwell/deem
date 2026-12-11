import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlparse, parse_qs

acc = {}
hist = {}
J = 'application/json'
NF = (404, {'error': 'not found'}, J)

def amount_ok(a):
    return isinstance(a, int) and not isinstance(a, bool) and a > 0

def handle(m, path, q, raw):
    p = path.strip('/').split('/')
    try:
        b = json.loads(raw) if raw else {}
    except ValueError:
        b = {}
    if not isinstance(b, dict):
        b = {}
    if p == ['accounts'] and m == 'POST':
        o = b.get('owner')
        if not isinstance(o, str) or not o:
            return 400, {'error': 'owner required'}, J
        i = len(acc) + 1
        acc[i] = {'id': i, 'owner': o, 'balance': 0}
        hist[i] = []
        return 201, acc[i], J
    if p == ['transfer'] and m == 'POST':
        a, f, t = b.get('amount'), b.get('from'), b.get('to')
        if not amount_ok(a):
            return 400, {'error': 'invalid amount'}, J
        if f == t:
            return 400, {'error': 'same account'}, J
        if f not in acc or t not in acc:
            return NF
        if acc[f]['balance'] < a:
            return 409, {'error': 'insufficient funds'}, J
        acc[f]['balance'] -= a
        acc[t]['balance'] += a
        hist[f].append({'type': 'transfer_out', 'amount': a})
        hist[t].append({'type': 'transfer_in', 'amount': a})
        return 200, {'from': acc[f], 'to': acc[t]}, J
    if p[0] == 'accounts' and len(p) >= 2 and p[1].isdigit() and int(p[1]) in acc:
        i = int(p[1])
        if len(p) == 2 and m == 'GET':
            return 200, acc[i], J
        if len(p) == 3 and p[2] == 'history' and m == 'GET':
            return 200, hist[i], J
        if len(p) == 3 and p[2] in ('deposit', 'withdraw') and m == 'POST':
            a = b.get('amount')
            if not amount_ok(a):
                return 400, {'error': 'invalid amount'}, J
            if p[2] == 'withdraw':
                if acc[i]['balance'] < a:
                    return 409, {'error': 'insufficient funds'}, J
                a = -a
            acc[i]['balance'] += a
            hist[i].append({'type': p[2], 'amount': abs(a)})
            return 200, acc[i], J
    return NF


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
