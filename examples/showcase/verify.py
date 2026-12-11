"""Check every showcase program: Deem output == Python output == the .out file, then count tokens.

Run from the repository root after `cargo build --release`:
    python examples/showcase/verify.py
Needs `pip install tiktoken` for the token table (o200k_base); without it only the output check runs.
"""
import glob
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.dirname(os.path.dirname(here))
deem = os.path.join(root, "target", "release", "deem.exe" if os.name == "nt" else "deem")
try:
    import tiktoken
    enc = tiktoken.get_encoding("o200k_base")
except Exception:
    enc = None

def run(cmd, data):
    r = subprocess.run(cmd, input=data, capture_output=True, cwd=root)
    return r.stdout.replace(b"\r\n", b"\n"), r.returncode

rows, bad = [], 0
for p in sorted(glob.glob(os.path.join(here, "*.deem"))):
    n = os.path.basename(p)[:-5]
    data = open(os.path.join(here, n + ".in"), "rb").read()
    a, ca = run([deem, "run", p], data)
    b, cb = run([sys.executable, os.path.join(here, n + ".py")], data)
    want = open(os.path.join(here, n + ".out"), "rb").read().replace(b"\r\n", b"\n")
    ok = ca == 0 and cb == 0 and a == b == want
    bad += not ok
    ta = tp = None
    if enc:
        ta = len(enc.encode(open(p, encoding="utf-8").read().strip()))
        tp = len(enc.encode(open(os.path.join(here, n + ".py"), encoding="utf-8").read().strip()))
    rows.append((n, ok, ta, tp))
    print(("ok   " if ok else "FAIL ") + n + ("" if ta is None else f"  deem {ta}  python {tp}"))
if enc:
    sa, sp = sum(r[2] for r in rows), sum(r[3] for r in rows)
    print(f"total  deem {sa}  python {sp}  ({100 * (sa - sp) / sp:+.0f}%)")
sys.exit(1 if bad else 0)
