words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"]
n = 200000
text = "  ".join(words[(i * i + 3 * i) % 8] for i in range(n))
cnt = {}
for w in text.split():
    u = w.upper()
    cnt[u] = cnt.get(u, 0) + 1
ks = sorted(cnt.keys(), key=lambda k: -cnt[k])
print(len(text), ks[0], cnt[ks[0]], ",".join(f"{k}={cnt[k]}" for k in ks))
