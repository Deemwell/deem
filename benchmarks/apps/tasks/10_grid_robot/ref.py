import sys

text = sys.stdin.read().split('\n')
k = text.index('')
g = text[:k]
cmds = ''.join(text[k + 1:])
r, c = next((i, row.index('R')) for i, row in enumerate(g) if 'R' in row)
d, bumps, seen = 0, 0, g[r][c] == 'G'
D = [(-1, 0), (0, 1), (1, 0), (0, -1)]
for ch in cmds:
    if ch == 'L':
        d = (d - 1) % 4
    elif ch == 'R':
        d = (d + 1) % 4
    elif ch == 'F':
        nr, nc = r + D[d][0], c + D[d][1]
        if 0 <= nr < len(g) and 0 <= nc < len(g[nr]) and g[nr][nc] != '#':
            r, c = nr, nc
            seen = seen or g[r][c] == 'G'
        else:
            bumps += 1
print(f'pos: {r},{c}')
print('facing:', 'NESW'[d])
print('bumps:', bumps)
print('goal:', 'reached' if seen else 'not reached')
