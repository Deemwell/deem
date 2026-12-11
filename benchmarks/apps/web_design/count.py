import os
D = os.path.dirname(os.path.abspath(__file__))
T = os.path.join(D, '..', 'tasks')
try:
    import tiktoken
    enc = tiktoken.get_encoding('o200k_base')
    tok = lambda s: len(enc.encode(s))
    mode = 'o200k'
except Exception:
    tok = lambda s: (len(s) + 3) // 4
    mode = 'len/4'
rd = lambda p: open(p, encoding='utf-8').read().strip()
tasks = ['01_kv_api', '02_todo_crud', '03_bank_api']
opts = sorted(d for d in os.listdir(D) if os.path.isdir(os.path.join(D, d)) and not d.startswith('__'))
print('tokenizer:', mode)
py = {t: tok(rd(os.path.join(T, t, 'ref.py'))) for t in tasks}
pt = sum(py.values())
print('%-12s' % 'option', *['%13s' % t for t in tasks], '%7s %8s %6s' % ('total', 'vs py', 'desc'))
print('%-12s' % 'python ref', *['%13d' % py[t] for t in tasks], '%7d' % pt)
for o in opts:
    r = {t: tok(rd(os.path.join(D, o, t + '.deem'))) for t in tasks}
    tot = sum(r.values())
    dsc = tok(rd(os.path.join(D, o, 'desc.txt')))
    print('%-12s' % o, *['%13d' % r[t] for t in tasks], '%7d %7.1f%% %6d' % (tot, 100 * (tot / pt - 1), dsc))
