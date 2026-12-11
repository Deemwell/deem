import sys
from collections import Counter

lv, ips, first, bad = Counter(), Counter(), None, 0
for line in sys.stdin:
    line = line.rstrip('\n')
    if not line.strip():
        continue
    p = line.split(' ', 3)
    if len(p) < 4 or p[1] not in ('ERROR', 'WARN', 'INFO'):
        bad += 1
        continue
    lv[p[1]] += 1
    ips[p[2]] += 1
    if p[1] == 'ERROR' and first is None:
        first = p[0] + ' ' + p[3]
for k in ('ERROR', 'WARN', 'INFO'):
    print(f'{k}: {lv[k]}')
print('Top IPs:')
for ip, n in sorted(ips.items(), key=lambda kv: (-kv[1], kv[0]))[:3]:
    print(ip, n)
print('First error:', first or 'none')
if bad:
    print('Malformed:', bad)
