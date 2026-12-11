"""Generate docs/COOKBOOK.md from examples/cookbook/*.deem (single source of truth;
recipes are verified by `deem test examples/cookbook` and by running them)."""
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CB = os.path.join(ROOT, "examples", "cookbook")
Deem = os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")

out = ["# Deem Cookbook — канонические рецепты", "",
       "Как правильно записать типичный процесс на Deem. Каждый рецепт — реальный файл в `examples/cookbook/`; он запускается в CI, а строки `//> выражение` проверяются командой `deem test`. Вывод ниже получен запуском, а не написан вручную.",
       "", "Стандартные модули на Deem (`#name`): `collections` (counts, uniq, chunk, flatten, argmax, top, group), `text` (words, capitalize, padl, count_sub, is_digits), `csv` (csv_rows, csv_records, csv_column), `stats` (avg, median, variance, stdev), `mathx` (isprime, gcd, lcm, clampf).", ""]
for f in sorted(os.listdir(CB)):
    if not f.endswith(".deem"):
        continue
    src = open(os.path.join(CB, f), encoding="utf-8").read()
    lines = src.splitlines()
    title = lines[0].removeprefix("// # ").strip()
    desc = lines[1].removeprefix("// ").strip()
    code = "\n".join(lines[2:]).strip()
    r = subprocess.run([Deem, "run", f], cwd=CB, capture_output=True, text=True)
    for tmp in os.listdir(CB):
        if tmp.endswith(".txt"):
            os.remove(os.path.join(CB, tmp))
    out += [f"## {title}", "", desc, "", "```deem", code, "```", "", "Вывод:", "```", r.stdout.strip(), "```", ""]
open(os.path.join(ROOT, "docs", "COOKBOOK.md"), "w", encoding="utf-8").write("\n".join(out))
print("docs/COOKBOOK.md:", sum(1 for f in os.listdir(CB) if f.endswith(".deem")), "recipes")
