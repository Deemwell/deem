import csv, sys
from collections import defaultdict

reg, qty, rows, skipped = defaultdict(float), defaultdict(int), 0, 0
with open(sys.argv[1], newline='') as f:
    for r in list(csv.reader(f))[1:]:
        try:
            if len(r) != 5:
                raise ValueError
            q, p = int(r[3]), float(r[4])
        except ValueError:
            skipped += 1
            continue
        rows += 1
        reg[r[1]] += q * p
        qty[r[2]] += q
out = [f'Total revenue: {sum(reg.values()):.2f}', f'Rows: {rows}']
if skipped:
    out.append(f'Skipped: {skipped}')
out.append('By region:')
out += [f'{k} {v:.2f}' for k, v in sorted(reg.items(), key=lambda kv: (-kv[1], kv[0]))]
if qty:
    top = min(qty, key=lambda k: (-qty[k], k))
    out.append(f'Top product: {top} ({qty[top]} units)')
else:
    out.append('Top product: none')
text = '\n'.join(out) + '\n'
open('report.txt', 'w').write(text)
print(text, end='')
