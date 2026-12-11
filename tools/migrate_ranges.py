"""One-off migration for the range change: `a..b` is now inclusive, `a..<b` excludes b.
Rewrites every `..` range operator in .deem files (outside strings and comments) to `..<`
so existing programs keep their meaning. Usage: py tools/migrate_ranges.py [paths...]"""
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def migrate(src):
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        if src.startswith("//", i):  # comment (incl. //> examples: they are code, migrate them)
            j = src.find("\n", i)
            j = n if j < 0 else j
            line = src[i:j]
            if line.startswith("//>"):
                body = line[3:]
                expr, sep, rest = body.partition("=>")
                out.append("//>" + migrate(expr) + sep + rest)
            else:
                out.append(line)
            i = j
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            out.append(src[i:j + 1])
            i = j + 1
        elif c == "'":
            j = i + 1
            while j < n and src[j] != "'":
                j += 2 if src[j] == "\\" else 1
            out.append(src[i:j + 1])
            i = j + 1
        elif src.startswith("..<", i):
            out.append("..<")
            i += 3
        elif src.startswith("..", i):
            out.append("..<")
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def main():
    paths = sys.argv[1:] or [os.path.join(ROOT, d) for d in ("tests", "examples", "std")]
    changed = 0
    for base in paths:
        files = [base] if os.path.isfile(base) else [os.path.join(r, f) for r, _, fs in os.walk(base) for f in fs if f.endswith(".deem")]
        for p in files:
            s = open(p, encoding="utf-8").read()
            t = migrate(s)
            if t != s:
                open(p, "w", encoding="utf-8", newline="").write(t)
                changed += 1
    print(changed, "files migrated")


if __name__ == "__main__":
    main()
