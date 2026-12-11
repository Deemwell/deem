"""Compare first-attempt code tokens / first-try / solved for result files of one suite.
  py -3.12 benchmarks/developer/cmp_arms.py <suite> <name1> <name2> ...   (name = middle of developer_<suite>_<name>_batch_<lang>.json, lang inferred)"""
import glob, json, os, sys
import tiktoken
enc = tiktoken.get_encoding("o200k_base")
suite = sys.argv[1]
for name in sys.argv[2:]:
    fs = glob.glob(f"benchmarks/results/developer_{suite}_{name}_batch_*.json")
    for f in fs:
        d = json.load(open(f, encoding="utf-8"))
        r = d["results"]
        tok = sum(len(enc.encode(x["codes"][0])) for x in r if x["codes"])
        ft = sum(1 for x in r if x["success"] and x["attempts"] == 1)
        ok = sum(1 for x in r if x["success"])
        print(f"{os.path.basename(f):60s} first-attempt code tokens {tok:5d}  first try {ft}/{len(r)}  solved {ok}/{len(r)}  prompt {d['results'][0].get('prompt_tokens')}")
