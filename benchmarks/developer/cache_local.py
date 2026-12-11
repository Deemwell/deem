"""Prompt cache on the local model (physics): Deem step9 no cache / cache, Deem core300 no cache, Python no cache.
usage: py -3.12 benchmarks/developer/cache_local.py [--port 1241] [--limit N]"""
import argparse, json, os, sys, time, urllib.request
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import spec_decode as sd  # noqa: E402
lb = sd.lb
ROOT = sd.ROOT


def gen(port, system, statement, cache):
    body = {"model": sd.MODEL, "temperature": 0.0, "max_tokens": 1200, "seed": 1, "cache_prompt": cache,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": statement}]}
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    t0 = time.perf_counter()
    with urllib.request.urlopen(req, timeout=900) as r:
        resp = json.loads(r.read())
    dt = time.perf_counter() - t0
    tm = resp.get("timings") or {}
    return {"text": resp["choices"][0]["message"]["content"], "tokens": resp["usage"]["completion_tokens"], "seconds": dt,
            "prompt_tokens": resp["usage"]["prompt_tokens"], "prompt_n_processed": tm.get("prompt_n"), "cache_n": tm.get("cache_n"),
            "prompt_ms": tm.get("prompt_ms"), "gen_ms": tm.get("predicted_ms")}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=1241)
    ap.add_argument("--limit", type=int)
    ap.add_argument("--out", default=os.path.join(ROOT, "benchmarks", "results", "cache_local.json"))
    a = ap.parse_args()
    plist = sd.prompts(sd.SUITE[: a.limit] if a.limit else sd.SUITE)
    step9 = open(os.path.join(ROOT, "spec", "prompt_step9.txt"), encoding="utf-8").read().strip()
    core = open(os.path.join(ROOT, "spec", "prompt_core300.txt"), encoding="utf-8").read().strip()
    arms = [("deem_step9_nocache", step9, False), ("deem_step9_cache", step9, True),
            ("deem_core300_nocache", core, False), ("python_nocache", lb.SYSTEM["python"], False)]
    pr = sd.start_server(a.port, [])
    out = {"model": sd.MODEL, "tasks": len(plist), "temperature": 0, "arms": {}}
    try:
        gen(a.port, lb.SYSTEM["python"], "Print hello.", False)
        for name, system, cache in arms:
            if cache:
                gen(a.port, system, "Print hello.", True)  # warm: caches the shared description prefix
            rows = []
            for tid, st in plist:
                r = gen(a.port, system, st, cache)
                r["task"] = tid
                rows.append(r)
                print(f"  [{name}] {tid:<20} {r['tokens']:>4} tok {r['seconds']:6.2f}s pp={r['prompt_ms']:.0f}ms", flush=True)
            tok = sum(r["tokens"] for r in rows)
            sec = sum(r["seconds"] for r in rows)
            pp = sum(r["prompt_ms"] or 0 for r in rows) / 1000
            gs = sum(r["gen_ms"] or 0 for r in rows) / 1000
            out["arms"][name] = {"tokens": tok, "seconds": round(sec, 2), "prompt_seconds": round(pp, 2), "gen_seconds": round(gs, 2),
                                 "tok_per_s": round(tok / sec, 2), "gen_tok_per_s": round(tok / gs, 2),
                                 "sec_per_program": round(sec / len(rows), 3), "prompt_tokens_first": rows[0]["prompt_tokens"],
                                 "prompt_n_processed_mean": round(sum(r["prompt_n_processed"] or 0 for r in rows) / len(rows), 1),
                                 "rows": rows}
    finally:
        sd.stop_server(pr)
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
    print(f"\n{'arm':<22}{'tokens':>7}{'total_s':>9}{'prompt_s':>9}{'gen_s':>8}{'s/prog':>8}{'tok/s':>7}{'gen tok/s':>10}{'pp_tok/prog':>12}")
    for n, s in out["arms"].items():
        print(f"{n:<22}{s['tokens']:>7}{s['seconds']:>9}{s['prompt_seconds']:>9}{s['gen_seconds']:>8}{s['sec_per_program']:>8}{s['tok_per_s']:>7}{s['gen_tok_per_s']:>10}{s['prompt_n_processed_mean']:>12}")


if __name__ == "__main__":
    main()
