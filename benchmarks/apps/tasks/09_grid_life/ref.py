import sys

lines = sys.stdin.read().split('\n')
R, C, G = map(int, lines[0].split())
g = [[ch == '#' for ch in lines[1 + i][:C]] for i in range(R)]
for _ in range(G):
    def n(r, c):
        return sum(g[r + dr][c + dc] for dr in (-1, 0, 1) for dc in (-1, 0, 1)
                   if (dr or dc) and 0 <= r + dr < R and 0 <= c + dc < C)
    g = [[(n(r, c) == 3) or (g[r][c] and n(r, c) == 2) for c in range(C)] for r in range(R)]
for row in g:
    print(''.join('#' if x else '.' for x in row))
print('alive:', sum(map(sum, g)))
