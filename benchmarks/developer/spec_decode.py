"""Speculative decoding (n-gram lookup) on the local model: speed and output identity.

Starts LM Studio's llama-server itself (own port, one server at a time), generates the
suite-40 programs for Deem and Python at temperature 0 with the same prompts as llm_bench.py
(physics N1), once without speculation and once per speculation mode, and records tokens/s,
seconds per program and whether the program text is identical to the baseline.

usage: py -3.12 benchmarks/developer/spec_decode.py [--port 1240] [--modes none,ngram-map-k,...]
                                                    [--pilot 6] [--limit N]
  --pilot N: first pick the fastest mode on N Deem tasks (cheap), then run the full comparison
             with "none" and that mode only. Without --pilot every mode in --modes runs fully.
"""
import argparse
import glob
import json
import os
import statistics
import subprocess
import sys
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import llm_bench as lb  # noqa: E402  (prompts, extract)
from tasks40 import T as SUITE  # noqa: E402  (llm_bench put benchmarks/generation on the path)

LMSTUDIO = os.path.join(os.path.expanduser("~"), ".lmstudio")
MODEL = "qwen2.5-coder-7b-instruct"
MODES = {
    "none": [],
    "ngram-simple": ["--spec-type", "ngram-simple", "--spec-ngram-simple-size-n", "4", "--spec-ngram-simple-size-m", "16"],
    "ngram-map-k": ["--spec-type", "ngram-map-k", "--spec-ngram-map-k-size-n", "4", "--spec-ngram-map-k-size-m", "16"],
    "ngram-map-k4v": ["--spec-type", "ngram-map-k4v", "--spec-ngram-map-k4v-size-n", "4", "--spec-ngram-map-k4v-size-m", "16"],
    "ngram-mod": ["--spec-type", "ngram-mod", "--spec-ngram-mod-n-match", "8", "--spec-ngram-mod-n-min", "4", "--spec-ngram-mod-n-max", "16"],
    "ngram-cache": ["--spec-type", "ngram-cache"],
}


def start_server(port, extra):
    backs = sorted(glob.glob(os.path.join(LMSTUDIO, "extensions", "backends", "llama.cpp-win-x86_64-nvidia-cuda12-avx2-*")))
    vend = sorted(glob.glob(os.path.join(LMSTUDIO, "extensions", "backends", "vendor", "win-llama-cuda12-vendor-*")))
    gg = sorted(glob.glob(os.path.join(LMSTUDIO, "models", "Qwen", "Qwen2.5-Coder-7B-Instruct-GGUF", "*.gguf")))
    if not backs or not gg:
        raise SystemExit("llama-server backend or model not found under ~/.lmstudio")
    env = dict(os.environ)
    env["PATH"] = backs[-1] + os.pathsep + (vend[-1] + os.pathsep if vend else "") + env.get("PATH", "")
    cmd = [os.path.join(backs[-1], "llama-server.exe"), "-m", gg[0], "--port", str(port), "--device", "CUDA0", "-ngl", "99",
           "-c", "16384", "-np", "1", "--alias", MODEL] + extra
    log = open(os.path.join(os.environ.get("TEMP", "."), f"spec_decode_{port}.log"), "w")
    pr = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT, env=env, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    for _ in range(240):
        if pr.poll() is not None:
            raise SystemExit(f"llama-server exited early (code {pr.returncode}); log: {log.name}")
        try:
            if urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=2).status == 200:
                return pr
        except Exception:  # noqa: BLE001
            time.sleep(1)
    pr.kill()
    raise SystemExit("llama-server did not become healthy in 240 s")


def stop_server(pr):
    pr.terminate()
    try:
        pr.wait(timeout=15)
    except subprocess.TimeoutExpired:
        pr.kill()
    time.sleep(2)


def prompts(tasks):
    out = []
    for t in tasks:
        outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
        st = (t["statement"] + "\nRead the input from standard input (one line) and print the answer."
              + f"\nExample input:\n{t['inputs'][0]}\nExpected output for it:\n{outs[0].strip()}\nThe program is also tested on other inputs.")
        out.append((t["id"], st))
    return out


def gen(port, lang, statement):
    system = lb.deem_system() if lang == "deem" else lb.SYSTEM[lang]
    body = {"model": MODEL, "temperature": 0.0, "max_tokens": 1200, "seed": 1, "cache_prompt": False,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": statement}]}
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    t0 = time.perf_counter()
    with urllib.request.urlopen(req, timeout=900) as r:
        resp = json.loads(r.read())
    dt = time.perf_counter() - t0
    tm = resp.get("timings") or {}
    return {"text": resp["choices"][0]["message"]["content"], "tokens": resp["usage"]["completion_tokens"], "seconds": dt,
            "gen_ms": tm.get("predicted_ms"), "prompt_ms": tm.get("prompt_ms"),
            "draft_n": tm.get("draft_n"), "draft_n_accepted": tm.get("draft_n_accepted")}


def run_mode(port, mode, plist, langs):
    pr = start_server(port, MODES[mode])
    res = {}
    try:
        gen(port, "python", "Print hello.")  # warm-up (CUDA graphs, caches)
        for lang in langs:
            rows = []
            for tid, st in plist:
                r = gen(port, lang, st)
                r["task"] = tid
                rows.append(r)
                print(f"  [{mode}] {lang:<6} {tid:<20} {r['tokens']:>4} tok  {r['seconds']:6.2f}s  {r['tokens'] / r['seconds']:6.1f} tok/s", flush=True)
            res[lang] = rows
    finally:
        stop_server(pr)
    return res


def summarize(rows):
    tok = sum(r["tokens"] for r in rows)
    sec = sum(r["seconds"] for r in rows)
    gen_s = sum((r["gen_ms"] or 0) for r in rows) / 1000
    dn = sum((r["draft_n"] or 0) for r in rows)
    da = sum((r["draft_n_accepted"] or 0) for r in rows)
    return {"programs": len(rows), "tokens": tok, "seconds": round(sec, 2), "tok_per_s": round(tok / sec, 2),
            "gen_tok_per_s": round(tok / gen_s, 2) if gen_s else None,
            "prompt_seconds": round(sum((r["prompt_ms"] or 0) for r in rows) / 1000, 2), "gen_seconds": round(gen_s, 2),
            "median_seconds_per_program": round(statistics.median(r["seconds"] for r in rows), 3),
            "draft_tokens": dn, "draft_accepted": da, "accept_rate": round(da / dn, 3) if dn else None}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=1240)
    ap.add_argument("--modes", default="ngram-simple,ngram-map-k,ngram-map-k4v,ngram-mod")
    ap.add_argument("--pilot", type=int, default=6, help="pick the best mode on N Deem tasks first (0: run all modes fully)")
    ap.add_argument("--limit", type=int, help="use only the first N tasks (smoke test)")
    ap.add_argument("--out", default=os.path.join(ROOT, "benchmarks", "results", "spec_decode.json"))
    args = ap.parse_args()
    tasks = SUITE[: args.limit] if args.limit else SUITE
    plist = prompts(tasks)
    modes = args.modes.split(",")
    out = {"model": MODEL, "tasks": len(plist), "temperature": 0, "port": args.port, "pilot": {}, "modes": {}}
    if args.pilot:
        cand = ["none"] + modes
        for m in cand:
            r = run_mode(args.port, m, plist[: args.pilot], ["deem"])
            out["pilot"][m] = summarize(r["deem"])
            print(f"pilot {m}: {out['pilot'][m]['tok_per_s']} tok/s", flush=True)
        best = max(modes, key=lambda m: out["pilot"][m]["tok_per_s"])
        out["best_mode"] = best
        modes = [best]
        full = ["none", best]
    else:
        full = ["none"] + modes
    raw = {}
    for m in full:
        raw[m] = run_mode(args.port, m, plist, ["deem", "python"])
        out["modes"][m] = {lang: summarize(rows) for lang, rows in raw[m].items()}
    base = raw["none"]
    for m in full[1:]:
        for lang in ("deem", "python"):
            s = out["modes"][m][lang]
            b = out["modes"]["none"][lang]
            same = [x["text"] == y["text"] for x, y in zip(base[lang], raw[m][lang])]
            s["speedup_time"] = round(b["seconds"] / s["seconds"], 3)
            s["speedup_tok_per_s"] = round(s["tok_per_s"] / b["tok_per_s"], 3)
            s["identical_outputs"] = sum(same)
            s["differing_tasks"] = [x["task"] for x, ok in zip(raw[m][lang], same) if not ok]
    ba, bp = out["modes"]["none"]["deem"], out["modes"]["none"]["python"]
    out["deem_over_python_time"] = {m: round(out["modes"][m]["deem"]["seconds"] / out["modes"][m]["python"]["seconds"], 3) for m in full}
    out["deem_over_python_tokens"] = round(ba["tokens"] / bp["tokens"], 3)
    out["texts"] = {m: {lang: {r["task"]: r["text"] for r in rows} for lang, rows in raw[m].items()} for m in full}
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
    print("\nmode           lang    tokens  seconds  tok/s  speedup  accept  identical")
    for m in full:
        for lang in ("deem", "python"):
            s = out["modes"][m][lang]
            print(f"{m:<14} {lang:<7} {s['tokens']:>6} {s['seconds']:>8} {s['tok_per_s']:>6} {s.get('speedup_time', 1.0):>8} "
                  f"{s['accept_rate'] if s['accept_rate'] is not None else '-':>7} {str(s.get('identical_outputs', '-')) + '/' + str(s['programs'])}")
    print("Deem/Python time ratio:", out["deem_over_python_time"], " tokens ratio:", out["deem_over_python_tokens"])
    print("written", args.out)


if __name__ == "__main__":
    main()
