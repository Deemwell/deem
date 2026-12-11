"""Раннер бенчмарка приложений P5.
  py -3.12 benchmarks/apps/run.py --ref                 # эталоны
  py -3.12 benchmarks/apps/run.py --dir <папка> [--cmd "py -3.12"] [--task id]
Решение: <папка>/<id>.<расширение> (по умолчанию .py). Запуск: <cmd> <файл> [PORT | args].
Задачи kind=http: сервер на 127.0.0.1:PORT (аргумент 1), тесты - шаги HTTP.
Задачи kind=cli: stdin/args/files -> stdout/out_files (cwd = временная папка)."""
import argparse, json, os, shlex, socket, subprocess, sys, tempfile, time, urllib.request, urllib.error
from pathlib import Path

ROOT = Path(__file__).parent / "tasks"

def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p

def subset(exp, got):
    if isinstance(exp, dict):
        return isinstance(got, dict) and all(k in got and subset(v, got[k]) for k, v in exp.items())
    if isinstance(exp, list):
        return isinstance(got, list) and len(exp) == len(got) and all(subset(a, b) for a, b in zip(exp, got))
    if isinstance(exp, bool) or isinstance(got, bool): return exp is got
    return exp == got

def http_step(port, st):
    url = f"http://127.0.0.1:{port}{st['path']}"
    data, hdr = None, {}
    if "json" in st: data = json.dumps(st["json"]).encode(); hdr["Content-Type"] = "application/json"
    elif "form" in st:
        from urllib.parse import urlencode
        data = urlencode(st["form"]).encode(); hdr["Content-Type"] = "application/x-www-form-urlencoded"
    elif "body" in st: data = st["body"].encode(); hdr["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, method=st["method"], headers=hdr)
    try:
        r = urllib.request.urlopen(req, timeout=5); code, raw = r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        code, raw = e.code, e.read().decode()
    if code != st["status"]: return f"{st['method']} {st['path']}: status {code}, expected {st['status']} ({raw[:80]})"
    if "expect" in st:
        try: got = json.loads(raw)
        except Exception: return f"{st['method']} {st['path']}: not JSON: {raw[:80]}"
        if not subset(st["expect"], got): return f"{st['method']} {st['path']}: got {raw[:120]}, expected {json.dumps(st['expect'])[:120]}"
    for sub in st.get("contains", []):
        if sub not in raw: return f"{st['method']} {st['path']}: missing {sub!r} in body"
    return None

def run_http(cmd, f, sc):
    port = free_port()
    p = subprocess.Popen(cmd + [str(f), str(port)], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    try:
        for _ in range(100):
            try: socket.create_connection(("127.0.0.1", port), 0.1).close(); break
            except OSError:
                if p.poll() is not None: return "server exited: " + p.stderr.read().decode()[-200:]
                time.sleep(0.1)
        else: return "server did not start"
        for st in sc["steps"]:
            err = http_step(port, st)
            if err: return err
        return None
    finally:
        p.kill(); p.wait(); p.stderr.close()

def norm(s): return "\n".join(l.rstrip() for l in s.strip().splitlines())

def run_cli(cmd, f, sc):
    with tempfile.TemporaryDirectory() as d:
        for n, c in sc.get("files", {}).items(): Path(d, n).write_text(c, encoding="utf-8")
        try:
            r = subprocess.run(cmd + [str(f)] + sc.get("args", []), input=sc.get("stdin", ""), capture_output=True,
                               text=True, cwd=d, timeout=10, encoding="utf-8")
        except subprocess.TimeoutExpired: return "timeout"
        if norm(r.stdout) != norm(sc["stdout"]):
            return f"stdout differs (rc={r.returncode}):\n--- got\n{norm(r.stdout)[:300]}\n--- expected\n{norm(sc['stdout'])[:300]}\n{r.stderr[-200:]}"
        for n, c in sc.get("out_files", {}).items():
            p = Path(d, n)
            if not p.exists() or norm(p.read_text(encoding="utf-8")) != norm(c): return f"file {n} differs/missing"
    return None

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", action="store_true"); ap.add_argument("--dir"); ap.add_argument("--ext", default="py")
    ap.add_argument("--cmd", default=None); ap.add_argument("--task"); ap.add_argument("--json")
    a = ap.parse_args()
    cmd = shlex.split(a.cmd) if a.cmd else [sys.executable, "-I"] if a.ref else [sys.executable]
    res = {}
    for td in sorted(ROOT.iterdir()):
        if a.task and td.name != a.task: continue
        t = json.loads((td / "tests.json").read_text(encoding="utf-8"))
        f = td / "ref.py" if a.ref else Path(a.dir).resolve() / f"{td.name}.{a.ext}"
        fails, n = [], len(t["scenarios"])
        if not f.exists(): fails = ["no solution file"]
        else:
            for sc in t["scenarios"]:
                err = (run_http if t["kind"] == "http" else run_cli)(cmd, f, sc)
                if err: fails.append(f"[{sc['name']}] {err}")
        res[td.name] = {"passed": n - len(fails) if f.exists() else 0, "total": n, "fails": fails}
        print(f"{'PASS' if not fails else 'FAIL'} {td.name} {res[td.name]['passed']}/{n}")
        for x in fails[:3]: print("   ", x)
    ok = sum(1 for v in res.values() if not v["fails"])
    print(f"tasks passed: {ok}/{len(res)}")
    if a.json: Path(a.json).write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding="utf-8")
    sys.exit(0 if ok == len(res) else 1)
main()
