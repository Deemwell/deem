import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlparse, parse_qs

import re
vars_ = {}
hist = []
J = 'application/json'
TOK = re.compile(r'\s*(?:(\d+(?:\.\d+)?)|([A-Za-z_]\w*)|(.))')

class Syn(Exception): pass
class Eval(Exception): pass

def tokens(s):
    out, i = [], 0
    s = s.rstrip()
    while i < len(s):
        m = TOK.match(s, i)
        i = m.end()
        if m.group(1): out.append(('n', float(m.group(1))))
        elif m.group(2): out.append(('v', m.group(2)))
        elif m.group(3) in '+-*/()': out.append((m.group(3), None))
        else: raise Syn()
    return out

def parse(t):
    pos = [0]
    def peek():
        return t[pos[0]][0] if pos[0] < len(t) else None
    def eat():
        pos[0] += 1
        return t[pos[0] - 1]
    def expr():
        n = term()
        while peek() in ('+', '-'):
            n = (eat()[0], n, term())
        return n
    def term():
        n = unary()
        while peek() in ('*', '/'):
            n = (eat()[0], n, unary())
        return n
    def unary():
        if peek() == '-':
            eat()
            return ('neg', unary())
        return atom()
    def atom():
        k = peek()
        if k in ('n', 'v'):
            return eat()
        if k == '(':
            eat()
            n = expr()
            if peek() != ')':
                raise Syn()
            eat()
            return n
        raise Syn()
    n = expr()
    if pos[0] != len(t):
        raise Syn()
    return n

def ev(n):
    k = n[0]
    if k == 'n': return n[1]
    if k == 'v':
        if n[1] not in vars_: raise Eval('unknown variable')
        return vars_[n[1]]
    if k == 'neg': return -ev(n[1])
    a = ev(n[1])
    b = ev(n[2])
    if k == '+': return a + b
    if k == '-': return a - b
    if k == '*': return a * b
    if b == 0: raise Eval('division by zero')
    return a / b

def num(x):
    return int(x) if x == int(x) else x

def handle(m, path, q, raw):
    try:
        b = json.loads(raw) if raw else {}
    except ValueError:
        b = {}
    if not isinstance(b, dict):
        b = {}
    if m == 'POST' and path == '/eval':
        e = b.get('expr')
        try:
            if not isinstance(e, str): raise Syn()
            tree = parse(tokens(e))
            r = num(ev(tree))
        except Syn:
            return 400, {'error': 'syntax'}, J
        except Eval as x:
            return 422, {'error': str(x)}, J
        hist.append({'expr': e, 'result': r})
        del hist[:-5]
        return 200, {'result': r}, J
    if m == 'POST' and path.startswith('/vars/'):
        v = b.get('value')
        if isinstance(v, bool) or not isinstance(v, (int, float)):
            return 400, {'error': 'bad value'}, J
        vars_[path[6:]] = v
        return 200, {'name': path[6:], 'value': v}, J
    if m == 'GET' and path == '/history':
        return 200, hist, J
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
