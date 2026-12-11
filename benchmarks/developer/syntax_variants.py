"""N5: language as data. Rewrite every solved Deem program (final run + step 1, all models/suites) with one surface rule
at a time and count o200k tokens. Each rule is a pure spelling change (same meaning), so the delta shows how much the
spelling of a construct costs. Regex rewriting outside string literals; approximate, but the same rule for all programs.

  py -3.12 benchmarks/developer/syntax_variants.py     # benchmarks/results/syntax_variants.json
"""
import legacy
import glob, json, os, re
import tiktoken

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
enc = tiktoken.get_encoding("o200k_base")
ntok = lambda s: len(enc.encode(s))

RULES = {
    # familiar spellings (what Python-trained models know)
    "for_in": [(r"@(\w+(?:,\w+)?):", r"for \1 in ")],
    "map_dot": [(r"\|:", ".map ")],
    "filter_dot": [(r"\|\?", ".filter ")],
    "lambda_arrow": [(r"\\(\w+(?:,\w+)*)\.", r"(\1)=>")],
    "comprehension_for": [(r"\[([^\[\]@]*?) @(\w+):", r"[\1 for \2 in ")],
    "break_kw": [(r"@\^", "break"), (r"@>", "continue")],
    "return_kw": [(r"\^(?=[\w\[(\"-])", "return ")],
    "ternary_if": [(r"\?(?!\?)([^:?]+):", r" if \1 else ")],
    # denser spellings
    "no_space_ops": [(r" ?([=+\-*/<>!]=?|&&|\|\|) ?", r"\1")],
    "unicode_for": [(r"@", "∀")],
    "unicode_map": [(r"\|:", "↦")],
    "unicode_lambda": [(r"\\", "λ")],
    "short_len": [(r"\blen\(", "#(")],
    "range_dots_unicode": [(r"\.\.<", "…<")],
}


def programs():
    seen = set()
    for f in legacy.rglob(os.path.join(ROOT, "benchmarks", "results", "developer_*_batch_deem.json")):
        if "_final_" not in f and "_step1_" not in f:
            continue
        for r in json.load(open(f, encoding="utf-8"))["results"]:
            if r.get("success") and r.get("codes"):
                c = r["codes"][-1]
                if c not in seen:
                    seen.add(c)
                    yield c


def apply(code, subs):
    parts = re.split(r'("(?:\\.|[^"\\])*")', code)  # keep string literals intact
    out = []
    for i, p in enumerate(parts):
        if i % 2 == 0:
            for a, b in subs:
                p = re.sub(a, b, p)
        out.append(p)
    return "".join(out)


def main():
    progs = list(programs())
    base = sum(ntok(c) for c in progs)
    res = {"programs": len(progs), "base_tokens": base, "rules": {}}
    for name, subs in RULES.items():
        new = [apply(c, subs) for c in progs]
        touched = sum(1 for a, b in zip(progs, new) if a != b)
        t = sum(ntok(c) for c in new)
        res["rules"][name] = {"tokens": t, "delta_pct": round((t - base) / base * 100, 2), "programs_touched": touched}
        print(f"{name:20s} {t:7d}  {res['rules'][name]['delta_pct']:+6.2f}%  touched {touched}")
    print("base", base, "programs", len(progs))
    json.dump(res, open(os.path.join(ROOT, "benchmarks", "results", "syntax_variants.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
