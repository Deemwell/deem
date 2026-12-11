"""B7v3: the model answers ONLY a family letter per task (round 1); the system enumerates the templates of that
family (12 families: the 7 of B7v2 + DP, SIM, PARSE, MATRIX, SORTKEY) and keeps the candidates that reproduce the
statement's example. If several behave differently, round 2 shows up to 4 of them only as their outputs on 2
distinguishing inputs picked by the script (mutations of the example's shape) and the model answers one letter.

  py -3.12 benchmarks/developer/scheme_synth_v3.py prompt [--suite fresh]
  py -3.12 benchmarks/developer/scheme_synth_v3.py choose --answer lab/runs/b7v3/round1_answer.txt [--suite fresh]
  py -3.12 benchmarks/developer/scheme_synth_v3.py eval --answer2 lab/runs/b7v3/round2_answer.txt [--suite fresh]
  py -3.12 benchmarks/developer/scheme_synth_v3.py dev --suite 40 --family DP [--task fib_n ...]   # development check

Files (suite fresh): lab/runs/b7v3/round1.txt, state.json, round2.txt; other suites get a _<suite> suffix.
Candidates run with the private binary lab/runs/b7/deem.exe (as scheme_synth.py). Templates are generic: they use
only library words (std/concepts.deem) and constants read from the statement text (numbers, capitalised words)."""
import legacy
import argparse
import concurrent.futures as cf
import importlib
import itertools
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import scheme_synth as ss  # noqa: E402

ROOT = ss.ROOT
V3 = os.path.join(ROOT, "lab", "runs", "b7v3")
RES = os.path.join(ROOT, "benchmarks", "results")
SUITES = {"40": "tasks40", "fresh": "tasks_fresh", "indep": "tasks_indep"}


def T(t, **kw):
    for k, v in kw.items():
        t = t.replace("<" + k + ">", str(v))
    return t


# ============================================================ new families
RANGES = ["1..n", "0..<n", "2..n", "1..<n", "0..n", "2..<n"]


def consts(ctx):
    ks = []
    for k in ctx.get("ints", []) + [2, 3, 5, 7, 10]:
        if k >= 2 and k not in ks:
            ks.append(k)
    return ks[:8]


def f_dp(ctx):
    # (1) linear recurrence a,b -> OP over an index n
    for (i0, i1) in [(0, 1), (1, 1), (1, 0), (2, 1), (1, 2), (0, 2), (0, 0)]:
        for op in ["a+b", "a+2*b", "2*a+b", "a+b+1", "b+1", "2*b", "3*b", "a*b", "b+2*a+1", "b+a+2", "3*b-a", "a+b*b"]:
            for r in ["1..n", "0..<n", "2..n"]:
                for out in ["a", "b"]:
                    yield T("n=nums[0] a=<i0> b=<i1> @i:<r>{t=<op> a=b b=t} <out>", i0=i0, i1=i1, op=op, r=r, out=out)
    for (i0, i1) in [(0, 1), (1, 1)]:
        for op in ["a+b", "a+2*b", "2*a+b", "b+1"]:
            for r in ["1..n", "0..<n"]:
                yield T("n=nums[0] a=<i0> b=<i1> r=[] @i:<r>{r.push(a) t=<op> a=b b=t} r", i0=i0, i1=i1, op=op, r=r)
    # (2) running best / current over the items (Kadane family)
    for ini in ["nums[0]", "0", "1"]:
        for srcs in ["nums[1..]", "nums"]:
            for f in ["max(x,cur+x)", "min(x,cur+x)", "max(x,cur*x)", "cur+x", "cur*x", "max(0,cur+x)", "max(x,cur+x,cur)", "cur*x%10", "cur+1"]:
                for g in ["max", "min"]:
                    for out in ["best", "cur"]:
                        yield T("best=<i> cur=<i> @x:<s>{cur=<f> best=<g>(best,cur)} <out>", i=ini, s=srcs, f=f, g=g, out=out)
    # (3) library dynamic programming words on the usual argument layouts
    A = ["nums", "nums[1..]", "nums[..<len(nums)-1]"]
    for w in ["lis"]:
        for a in A:
            yield f"{w}({a})"
            yield f"len({w}({a}))"
    for w in ["lcs", "edit"]:
        for a, b in [("ws[0]", "ws[1]"), ("lower(ws[0])", "lower(ws[1])")]:
            yield f"{w}({a},{b})"
    for w in ["ways", "mincoins"]:
        for t, c in [("nums[0]", "nums[1..]"), ("nums[-1]", "nums[..<len(nums)-1]")]:
            yield f"{w}({t},{c})"
        for t, c in [("nums[1]", "nums[2..]"), ("nums[0]", "nums[2..]")]:
            yield f"{w}({t},{c})"
    for cap, it in [("nums[0]", "chunks(nums[1..],2)"), ("nums[-1]", "chunks(nums[..<len(nums)-1],2)")]:
        yield f"knap({cap},{it})"
    # (4) one-dimensional table: dp[i] from dp[i-s] for a set of steps S
    for S in ["[1,2]", "[1,2,3]", "[1,3,5]", "[1,2,5]", "[1,3]", "[2,3]", "[1,5,10]", "nums[1..]", "nums[..<len(nums)-1]", "[1,2,3,4,5,6]"]:
        tgt = "n=nums[0]" if S.startswith("nums[1") or S.startswith("[") else "n=nums[-1]"
        for init, upd, out in [("0", "dp[i]+=dp[i-s]", "dp[n]"), ("0", "dp[i]+=dp[i-s]", "sum(dp)")]:
            yield T("<tgt> S=<S> dp=fill(n+1,<init>) dp[0]=1 @i:1..n{@s:S{i>=s?<upd>}} <out>", tgt=tgt, S=S, init=init, upd=upd, out=out)
        for big in ["1000000000"]:
            yield T("<tgt> S=<S> dp=fill(n+1,<big>) dp[0]=0 @i:1..n{@s:S{i>=s&&dp[i-s]+1<dp[i]?dp[i]=dp[i-s]+1}} dp[n]>=<big>?-1:dp[n]", tgt=tgt, S=S, big=big)
    # (5) best of items under a constraint on the previous choice (house robber style)
    for srcs in ["nums", "nums[1..]"]:
        for k in [2, 3]:
            yield T("d=fill(len(<s>)+<k>,0) @i:0..<len(<s>){d[i+<k>]=max(d[i+<k>-1],d[i]+<s>[i])} d[len(<s>)+<k>-1]", s=srcs, k=k)


VOW = 'contains("aeiou",lower(_))'


def f_sim(ctx):
    Ks = consts(ctx)
    E = ["i", "i*i", "sum(divisors(i))-i", "len(divisors(i))", "sum(digits(i))", "isprime(i)?1:0", "steps(i,\\x.x>1,\\x.x%2==0?x/2:3*x+1)", "i*(i+1)/2"]
    for k in Ks:
        E += [f"i*i%{k}", f"i%{k}", f"i*{k}", f"i%{k}==0?i:0", f"i/{k}"]
    P = ["isprime(_)", "sum(divisors(_))==2*_", "ispal(str(_))", "len(divisors(_))==2"]
    for k in Ks:
        P += [f"_%{k}==0", f"sum(digits(_))%{k}==0", f"_%{k}==1", f"_%{k}!=0"]
    for R in RANGES:
        for e in E:
            yield f"n=nums[0] sum([{e} @i:{R}])"
            yield f"n=nums[0] max([{e} @i:{R}])"
            yield f"n=nums[0] [{e} @i:{R}]"
            yield f"f(i)={e} n=nums[0] m=maxby([i @i:{R}],f) [m,f(m)]"
            yield f"f(i)={e} n=nums[0] m=maxby([i @i:{R}],f) m"
            yield f"f(i)={e} n=nums[0] m=minby([i @i:{R}],f) [m,f(m)]"
        for p in P:
            yield f"n=nums[0] r=[i @i:{R}]|?{p} r?r:\"none\""
            yield f"n=nums[0] [i @i:{R}]|?{p}"
            yield f"n=nums[0] len([i @i:{R}]|?{p})"
            yield f"n=nums[0] sum([i @i:{R}]|?{p})"
            yield f"n=nums[0] r=[i @i:{R}]|?{p} [len(r),r[-1]]"
    # a word for multiples (statement gives the numbers and the words)
    ints = [k for k in ctx.get("ints", []) if k >= 2][:3]
    words = ctx.get("words", [])[:4]
    for a, b in itertools.permutations(ints, 2):
        for w1, w2 in itertools.permutations(words, 2):
            for R in RANGES[:2]:
                yield T('n=nums[0] [i%<a>==0&&i%<b>==0?"<w1><w2>":i%<a>==0?"<w1>":i%<b>==0?"<w2>":i @i:<R>]', a=a, b=b, w1=w1, w2=w2, R=R)
                yield T('n=nums[0] [i%<a>==0&&i%<b>==0?"<w1>":i%<a>==0?"<w1>":i%<b>==0?"<w2>":i @i:<R>]', a=a, b=b, w1=w1, w2=w2, R=R)
    # scan the characters of the line
    for s in ["line", "lower(line)"]:
        for p in ["isalpha(_)", "isdigit(_)", VOW, "isupper(_)", "_==\" \"", f"!({VOW})&&isalpha(_)", "!isalpha(_)"]:
            yield f"len(chars({s})|?{p})"
            yield f"join(chars({s})|?{p},\"\")"
            yield f"join(chars({s})|?!({p}),\"\")"
        for fn in ["unique", "rev", "sort", "x=>unique(sort(_))"]:
            if "=>" in fn:
                yield f"join(unique(sort(chars({s}))),\"\")"
            else:
                yield f"join({fn}(chars({s})),\"\")"
        yield f"join(unique(chars({s})|?isalpha(_)),\"\")"
        yield f"join(sort(unique(chars({s})|?isalpha(_))),\"\")"
        yield f"len(unique(chars({s})|?isalpha(_)))"
    # running state over the items: balance / counters with a reset
    for srcs in ["chars(line)", "nums", "ws"]:
        for upd in ["a+1", "a+(b>0?1:-1)", "b>=a?b:a", "a+(b%2)", "a+(b==0?1:0)"]:
            yield f"fold({srcs},0,\\a,b.{upd})"
    for open_, close in [("(", ")"), ("[", "]"), ("{", "}")]:
        yield T('b=0 ok=true @c:chars(line){c=="<o>"?b+=1:c=="<c>"?b-=1 b<0?ok=false} yn(ok&&b==0)', o=open_, c=close)
    yield "yn(unmatched(line)==-1)"
    yield "unmatched(line)"


def f_parse(ctx):
    ex = ctx.get("example", "")
    # (1) a whole expression
    for w in ["calc(line)", "rpn(line)", "tokens(line)", "unmatched(line)", "yn(unmatched(line)==-1)", "len(tokens(line))"]:
        yield w
    yield "join(tokens(line),\" \")"
    yield "yn(ispal(join(chars(lower(line))|?isalpha(_),\"\")))"
    # (2) per-word lines
    G = ["len(w)", "len(chars(lower(w))|?" + VOW + ")", "len(chars(w)|?isupper(_))", "len(unique(chars(w)))", "sum(ints(w))",
         "sum(digits(int(w)))", "ord(w[0])", "len(chars(w)|?isdigit(_))", "len(chars(w)|?isalpha(_))", "sum(digits(abs(int(w))))", "int(w)*int(w)",
         "str(int(w))", "int(w)%2==0?\"even\":\"odd\"", "yn(ispal(w))", "yn(isprime(int(w)))", "akey(w)", "base(int(w),2)", "upper(w)", "title(w)", "rev(chars(w))"]
    for g in G:
        for src in ["ws", "unique(ws)", "sort(ws)"]:
            yield T('[w+" "+str(<g>) @w:<s>]', g=g, s=src)
            yield T('[<g> @w:<s>]', g=g, s=src)
            yield T('[[w,<g>] @w:<s>]', g=g, s=src)
            yield T('[str(<g>)+" "+w @w:<s>]', g=g, s=src)
    # (3) two parts split by a separator
    seps = [s for s in ["|", ";", ",", "/", ":", "-", "="] if s in ex] or ["|"]
    EXP = ["sum([x*y @[x,y]:zip(a,b)])", "merge(a,b)", "sort(a+b)", "a+b", "[x+y @[x,y]:zip(a,b)]", "[x*y @[x,y]:zip(a,b)]", "sum(a)-sum(b)", "sum(a)+sum(b)",
           "sort(unique(a+b))", "unique(a+b)", "a|?_ in b", "unique(a|?_ in b)", "a|?!(_ in b)", "sort(a|?_ in b)", "len(a)", "[len(a),len(b)]", "[sum(a),sum(b)]", "[max(a),max(b)]",
           "gcd(sum(a),sum(b))", "[x-y @[x,y]:zip(a,b)]", "max([abs(x-y) @[x,y]:zip(a,b)])", "sum([abs(x-y) @[x,y]:zip(a,b)])", "yn(sort(a)==sort(b))", "yn(a==b)",
           "rev(a)+rev(b)", "[x @x:a]+[x @x:b]", "sort(a)+sort(b)", "zip(a,b)", "[max(x,y) @[x,y]:zip(a,b)]", "[min(x,y) @[x,y]:zip(a,b)]",
           "sum(a|:_*_)", "mean(a+b)", "median(a+b)", "len(a+b)", "len(unique(a+b))", "sum(a)*sum(b)", "bsearch(a,b[0])"]
    for sp in seps:
        for e in EXP:
            yield T('p=split(line,"<sp>") a=ints(p[0]) b=ints(p[1]) <e>', sp=sp, e=e)
    # (4) a number then a text
    for sh in ["k", "-k"]:
        yield T('k=int(ws[0]) t=join(ws[1..]," ") caesar(t,<sh>)', sh=sh)
    for sh in ["k", "-k"]:
        yield T('k=int(ws[-1]) t=join(ws[..<len(ws)-1]," ") caesar(t,<sh>)', sh=sh)
    yield 'k=int(ws[0]) rotate(nums[1..],k)'
    # (5) key:value pieces
    for sep in ["-:,", ":", "=,", "-", "/", ".:", ",;"]:
        yield f'p=parts(line,"{sep}") p'
        yield f'p=parts(line,"{sep}") len(p)'
        yield f'p=parts(line,"{sep}") sum(ints(join(p," ")))'
        yield f'p=parts(line,"{sep}") join(p," ")'
        yield f'p=parts(line,"{sep}") join(rev(p),"{sep[0]}")'
        yield f'p=parts(line,"{sep}") join(sort(p),"{sep[0]}")'
        yield f'p=parts(line,"{sep}") join(p|:int|:_+1,"{sep[0]}")'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) [a,b,c]'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) a*10000+b*100+c'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) (a+b+c)%7'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) (a*b+c)%7'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) (c-b)*60+a'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) c=int(p[2]) a*3600+b*60+c'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) a*60+b'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) [a/60,a%60]'
        yield f'p=parts(line,"{sep}") a=int(p[0]) b=int(p[1]) max(a,b)-min(a,b)'


def f_matrix(ctx):
    ex = ctx.get("example", "")
    seps = [s for s in [";", "|", "/", ","] if s in ex] or [";"]
    EXP = ["transpose(m)", "rot90(m)", "rot90(rot90(m))", "rot90(rot90(rot90(m)))", "rev(m)", "m|:rev", "spiral(m)", "det(m)", "mmul(m,m)", "mmul(m,transpose(m))",
           "m|:sum", "transpose(m)|:sum", "m|:max", "m|:min", "transpose(m)|:max", "transpose(m)|:min", "sum(m|:sum)", "max(flatten(m))", "min(flatten(m))", "sum(flatten(m))",
           "sum([m[i][i] @i:0..<len(m)])", "sum([m[i][len(m)-1-i] @i:0..<len(m)])", "flatten(m)", "len(m)", "[len(m),len(m[0])]", "m|:sort", "sort(flatten(m))",
           "m|:mean", "[m[i][i] @i:0..<len(m)]", "m|:len", "transpose(m)|:sort", "sortby(m,\\r.sum(r))", "rev(transpose(m))", "transpose(rev(m))", "m|:(\\r.r[0])", "m[0]", "m[-1]",
           "transpose(m)[0]", "transpose(m)[-1]", "m|:(\\r.r[-1])", "[sum(m|:sum),max(flatten(m)),min(flatten(m))]", "len(flatten(m)|?_>0)", "sum([sum(r[..<2]) @r:m])",
           "yn(m==transpose(m))", "yn(len(unique(flatten(m)))==len(flatten(m)))", "sum(m|:(\\r.sum(r)))-sum([m[i][i] @i:0..<len(m)])",
           "m|:(\\r.sum(r)%2)", "mmul(m,m)|:sum", "m|:(\\r.r|:(\\x.x*x)|sum)"]
    for sp in seps:
        for e in EXP:
            for fm in ["X", "J"]:
                body = e if fm == "X" else f'join(({e})|:(\\r.join(r," ")),"{sp}")'
                yield T('m=split(line,"<sp>")|:ints <b>', sp=sp, b=body)
    # a grid of characters
    vals = []
    for c in ex:
        if c not in vals and c not in "; |/,\n" and not c.isspace():
            vals.append(c)
    vals = vals[:5]
    GE = ["transpose(m)", "rot90(m)", "rot90(rot90(m))", "rot90(rot90(rot90(m)))", "rev(m)", "m|:rev", "rev(transpose(m))", "transpose(rev(m))"]
    for sp in seps:
        for e in GE:
            yield T('m=grid(line,"<sp>") join((<e>)|:(\\r.join(r,"")),"<sp>")', sp=sp, e=e)
            yield T('m=grid(line,"<sp>") (<e>)|:(\r.join(r,""))', sp=sp, e=e)
        for v in vals:
            for e in ["len(regions(m,\"<v>\"))", "max([len(r) @r:regions(m,\"<v>\")]+[0])", "len(cells(m,\"<v>\"))", "len(regions(m,\"<v>\"))>1?\"yes\":\"no\"",
                      "min([len(r) @r:regions(m,\"<v>\")]+[100000])", "cells(m,\"<v>\")", "cells(m,\"<v>\")[0]", "sum([count(r,\"<v>\") @r:m])", "m|:(\\r.count(r,\"<v>\"))",
                      "transpose(m)|:(\\r.count(r,\"<v>\"))", "yn(len(regions(m,\"<v>\"))==1)"]:
                yield T('m=grid(line,"<sp>") ', sp=sp) + e.replace("<v>", v)


def f_sortkey(ctx):
    Ks = consts(ctx)
    STR = ["ws", "unique(ws)", "ws[1..]", "chars(line)", "chars(lower(line))|?isalpha(_)", "chars(line)|?isalpha(_)"]
    NUM = ["nums", "unique(nums)", "nums[1..]"]
    SRC = STR + NUM
    PRE = ["{}", "sort({})", "rev(sort({}))"]
    SKEY = ["len(x)", "-len(x)", "x", "lower(x)", "x[-1]", "x[0]"]
    NKEY = ["-x", "x", "abs(x)", "-abs(x)", "x%10", "x%2", "sum(digits(x))"]
    FORM = ["{}", "{}[..<1]", "{}[..<2]", "{}[..<3]", "{}[0]", "{}[-1]"]
    for s in SRC:
        for pre in PRE:
            base = pre.replace("{}", s)
            for k in (SKEY if s in STR else NKEY):
                core = f"sortby({base},\\x.{k})"
                for fm in FORM:
                    yield fm.replace("{}", core)
                yield f"maxby({base},\\x.{k})"
                yield f"minby({base},\\x.{k})"
    # distinct order statistics with a fallback
    for s in ["nums", "ws", "chars(line)"]:
        for d in [0, 1, 2]:
            yield f"first(rev(sort(unique({s})))[{d}..],\"none\")"
            yield f"first(sort(unique({s}))[{d}..],\"none\")"
            yield f"first(rev(sort({s}))[{d}..],\"none\")"
            yield f"first(sort({s})[{d}..],\"none\")"
        for k in [2, 3]:
            yield f"r=sort(unique({s})) len(r)>={k}?r[-{k}]:\"none\""
            yield f"r=sort(unique({s})) len(r)>={k}?r[{k-1}]:\"none\""
            yield f"sum(rev(sort({s}))[..<{k}])"
            yield f"sum(sort({s})[..<{k}])"
            yield f"rev(sort({s}))[..<{k}]"
            yield f"sort({s})[..<{k}]"
            yield f"sort({s})[-{k}:]"
            yield f"sort({s})[{k}:]"
    # most frequent items
    for s in SRC[:7]:
        for pre in PRE:
            base = pre.replace("{}", s)
            yield f"top(freq({base}),1)[0]"
            yield f"top(freq({base}),1)"
            for k in [1, 2, 3] + Ks[:3]:
                yield f"m=freq({base}) [[k,m[k]] @k:top(m,{k})]"
                yield f"m=freq({base}) top(m,{k})"
                yield f"m=freq({base}) [k+\":\"+str(m[k]) @k:top(m,{k})]"
            yield f"m=freq({base}) [[k,m[k]] @k:sortby(keys(m),\\k.-m[k])]"
            yield f"m=freq({base}) [[k,m[k]] @k:sortby(keys(m),\\k.m[k])]"
            yield f"m=freq({base}) minby(keys(m),\\k.m[k])"
            yield f"m=freq({base}) maxby(keys(m),\\k.m[k])"
            yield f"m=freq({base}) len(keys(m))"
            yield f"m=freq({base}) [k @k:keys(m)|?m[_]>1]"
            yield f"m=freq({base}) [k @k:keys(m)|?m[_]==1]"
            yield f"m=freq({base}) first([k @k:keys(m)|?m[_]==1],\"none\")"
    # group by a key and order the groups
    for s in ["ws", "nums"]:
        for k in ["len(x)", "x[0]", "x%10", "x/10*10", "x%2", "sum(digits(x))", "akey(x)"]:
            if s == "nums" and k in ("x[0]", "akey(x)"):
                continue
            yield f"g=groupby({s},\\x.{k}) [[k,len(g[k])] @k:sort(keys(g))]"
            yield f"g=groupby({s},\\x.{k}) [join(g[k],\" \") @k:sort(keys(g))]"
            yield f"g=groupby({s},\\x.{k}) [[k]+g[k] @k:sort(keys(g))]"
            yield f"g=groupby({s},\\x.{k}) [len(g[k]) @k:sort(keys(g))]"
            yield f"g=groupby({s},\\x.{k}) maxby(keys(g),\\k.len(g[k]))"
            yield f"g=groupby({s},\\x.{k}) len(keys(g))"


def f_head_extra(ctx):
    for a in ["t=nums[0] L=nums[1..]", "t=nums[-1] L=nums[..<len(nums)-1]"]:
        yield a + ' r=pairsum(L,t) r?r:"none"'
        yield a + ' r=pairsum(L,t) r?r:-1'
        yield a + ' r=pairsum(L,t) r?join(r," "):"none"'
        yield a + ' [count(L,t),index(L,t)]'
        yield a + ' L|?_>t'
        yield a + ' L|?_<t'
        yield a + ' len(L|?_<t)'
        yield a + ' len(L|?_>t)'
        yield a + ' len(L|?_==t)'
        yield a + ' yn(t in L)'
        yield a + ' sum(L|?_<=t)'
        yield a + ' L|:_*t'
        yield a + ' L|:_+t'
        yield a + ' L[..<t]'
        yield a + ' L[t..]'
        yield a + ' sort(L)[..<t]'
        yield a + ' rev(sort(L))[..<t]'
        yield a + ' rotate(L,-t)'
        yield a + ' rotate(L,t)'
        yield a + ' window(L,t)|:max'
        yield a + ' window(L,t)|:min'
        yield a + ' window(L,t)|:sum'
        yield a + ' window(L,t)|:(\\w.sum(w)/t)'
        yield a + ' window(L,t)|:(\\w.max(w)-min(w))'
        yield a + ' maxby(window(L,t),\\w.sum(w))'
        yield a + ' max(window(L,t)|:sum)'
        yield a + ' min(window(L,t)|:sum)'


SEARCH = {
    "APPLY": lambda ctx: ss.s_apply(), "YN": lambda ctx: ss.s_yn(), "MAPWORDS": lambda ctx: ss.s_mapwords(),
    "SCAN": lambda ctx: ss.s_scan(), "ITER": lambda ctx: ss.s_iter(), "COUNT": lambda ctx: ss.s_count(),
    "HEAD": lambda ctx: itertools.chain(ss.s_head(), f_head_extra(ctx)),
    "DP": f_dp, "SIM": f_sim, "PARSE": f_parse, "MATRIX": f_matrix, "SORTKEY": f_sortkey,
}

FAMILIES = [
    ("A", "APPLY", "apply one or two standard functions to the numbers or to the line (sum, max, median, mode, digits, base conversion, gcd...) and print one value or a short list of values"),
    ("B", "YN", "answer yes or no by checking one property of a number or a word (prime, palindrome, anagram...)"),
    ("C", "MAPWORDS", "transform each word (or reorder the words) and join them back into one line"),
    ("D", "SCAN", "a running or cumulative computation over the numbers (each step uses the previous result)"),
    ("E", "ITER", "repeat one step on a number until a condition holds and print how many steps"),
    ("F", "HEAD", "the first (or last) number is a parameter and the rest is a list (rotate, search, windows, pair sums, counting against the parameter)"),
    ("G", "COUNT", "count the items by some key and print key:count lines in sorted order"),
    ("H", "DP", "dynamic programming: a recurrence over an index or over the items (Fibonacci-like sequences, best sum, longest subsequence, edit distance, number of ways, coins, knapsack)"),
    ("I", "SIM", "simulate a process or loop over a range of numbers or over the characters: per-number formulas, filters with a test (perfect, prime...), counters, scanning a text, brackets"),
    ("J", "PARSE", "split the line into fields (words, parts around a separator such as | or -, a number followed by a text, an expression to evaluate) and transform the fields"),
    ("K", "MATRIX", "the input is a matrix or a grid of cells written as rows (separated by ; or similar): transpose, rotate, row/column sums, determinant, spiral, regions of cells"),
    ("L", "SORTKEY", "sort or select by a key: sort with a key, top-k, k-th largest, longest/shortest, most frequent item, group by a key"),
    ("M", None, "none of these"),
]
FAM = {l: f for l, f, _ in FAMILIES}


# ============================================================ infrastructure
def load_suite(name):
    mod = importlib.import_module(SUITES[name])
    return {t["id"]: t for t in mod.T}


_ref = {}


def expected(t, inp):
    k = (t["id"], inp)
    if k not in _ref:
        _ref[k] = subprocess.run([sys.executable, "-c", t["ref"]], input=inp + "\n", capture_output=True, text=True).stdout
    return _ref[k]


def mine(t):
    st = t["statement"]
    ints = []
    for m in re.findall(r"(?<![\w.])\d+(?![\w.])", st):
        if int(m) not in ints:
            ints.append(int(m))
    words = []
    for m in re.finditer(r"(?<![.!?]\s)(?<!^)\b([A-Z][a-z]{2,}(?:[A-Z][a-z]+)*)\b", st):
        w = m.group(1)
        if w not in words:
            words.append(w)
    # drop compound words that are concatenations of two others (e.g. FizzBuzz)
    words = [w for w in words if not any(w == a + b for a in words for b in words)]
    return {"ints": ints, "words": words, "example": t["inputs"][0]}


def suffix(suite):
    return "" if suite == "fresh" else "_" + suite


def paths(suite):
    s = suffix(suite)
    return {"round1": os.path.join(V3, f"round1{s}.txt"), "state": os.path.join(V3, f"state{s}.json"),
            "round2": os.path.join(V3, f"round2{s}.txt"), "ans1": os.path.join(V3, f"round1_answer{s}.txt"),
            "ans2": os.path.join(V3, f"round2_answer{s}.txt"), "out": os.path.join(RES, f"b7v3_{suite}.json")}


def run_cands(cands, inputs, tmpd, pool=8):
    """outputs[k][j] = normalized output of candidate k on inputs[j]"""
    files = []
    for k, c in enumerate(cands):
        p = os.path.join(tmpd, f"c{len(os.listdir(tmpd))}_{k}.deem")
        open(p, "w", encoding="utf-8", newline="\n").write(c)
        files.append(p)

    def one(a):
        k, j = a
        return ss.norm(ss.runp(files[k], inputs[j]))

    jobs = [(k, j) for k in range(len(cands)) for j in range(len(inputs))]
    with cf.ThreadPoolExecutor(pool) as ex:
        res = list(ex.map(one, jobs))
    out = [[None] * len(inputs) for _ in cands]
    for (k, j), r in zip(jobs, res):
        out[k][j] = r
    return out


def search(fam, t, tmpd):
    """-> (n_candidates, passing candidate sources in generation order)"""
    ctx = mine(t)
    cands = list(dict.fromkeys(SEARCH[fam](ctx)))
    ex_in = t["inputs"][0]
    want = ss.norm(expected(t, ex_in))
    out = run_cands(cands, [ex_in], tmpd)
    return len(cands), [c for c, o in zip(cands, out) if o[0] == want]


def hidden_ok(t, src, tmpd):
    p = os.path.join(tmpd, f"h{len(os.listdir(tmpd))}.deem")
    open(p, "w", encoding="utf-8", newline="\n").write(src)
    return all(ss.norm(ss.runp(p, i)) == ss.norm(expected(t, i)) for i in t["inputs"])


# ---------------------------------------------------------- distinguishing inputs
def mutate(example, n, seed=1):
    rnd = random.Random(seed)
    toks = re.findall(r"-?\d+|[A-Za-z]+|\s+|[^\sA-Za-z\d]", example)
    nums_idx = [i for i, t in enumerate(toks) if re.fullmatch(r"-?\d+", t)]
    word_idx = [i for i, t in enumerate(toks) if re.fullmatch(r"[A-Za-z]+", t)]
    vals = [int(toks[i]) for i in nums_idx]
    # strictly ascending runs of >= 3 numeric tokens keep that property
    runs, s = [], 0
    for i in range(1, len(vals) + 1):
        if i == len(vals) or vals[i] <= vals[i - 1]:
            if i - s >= 3:
                runs.append(list(range(s, i)))
            s = i
    letters = sorted({c.lower() for t in toks for c in t if c.isalpha()}) or list("abc")
    seen, outs = {example}, []
    attempts = 0
    while len(outs) < n and attempts < n * 30:
        attempts += 1
        nt = list(toks)
        for pos, i in enumerate(nums_idx):
            old = toks[i]
            d = len(old.lstrip("-"))
            d = max(1, d + rnd.choice([-1, 0, 0, 0, 1]))
            lo = 10 ** (d - 1) if d > 1 else 0
            v = rnd.randint(lo, 10 ** d - 1)
            if old.startswith("-") and rnd.random() < 0.6:
                v = -v
            nt[i] = str(v)
        for r in runs:
            vs = sorted({int(nt[nums_idx[p]]) for p in r})
            while len(vs) < len(r):
                vs = sorted(set(vs) | {rnd.randint(0, 10 ** 2)})
            for p, v in zip(r, vs[:len(r)]):
                nt[nums_idx[p]] = str(v)
        if rnd.random() < 0.5 and len(nums_idx) >= 2:      # a number from the example repeated / shared
            a, b = rnd.sample(nums_idx, 2)
            nt[b] = nt[a]
        for i in word_idx:
            old = toks[i]
            L = max(1, len(old) + rnd.choice([-1, 0, 0, 1]))
            alpha = letters if rnd.random() < 0.6 else letters + rnd.sample("abcdefghijklmnopqrstuvwxyz", 2)
            w = "".join(rnd.choice(alpha) for _ in range(L))
            if old[0].isupper():
                w = w.capitalize()
            if old.isupper() and len(old) > 1:
                w = w.upper()
            nt[i] = w
        if len(word_idx) >= 2 and rnd.random() < 0.5:     # related words: anagram, copy, reversed
            a, b = rnd.sample(word_idx, 2)
            w = nt[a]
            nt[b] = rnd.choice([w[::-1], "".join(rnd.sample(w, len(w))), w, w.swapcase()])
        if len(word_idx) == 1 and rnd.random() < 0.4:     # palindromes
            w = nt[word_idx[0]]
            h = w[:max(1, len(w) // 2)]
            nt[word_idx[0]] = h + h[::-1] if rnd.random() < 0.5 else h + w[0] + h[::-1]
        s2 = "".join(nt)
        if s2 not in seen:
            seen.add(s2)
            outs.append(s2)
    return outs


def show(o):
    o = o.strip()
    if not o:
        return "(no output)"
    return o if len(o) <= 160 else o[:157] + "..."


def build_question(cands, t, tmpd, cap=200, pool_n=12):
    """-> dict(options=[cand src..<=4], inputs=[2 inputs], outputs=[[out per input] per option], classes, truncated)"""
    pool = mutate(t["inputs"][0], pool_n)
    ex = t["inputs"][0]
    numeric = not re.search(r"[A-Za-z]", ex)           # prior: use the kind of source the example input has
    texty = not re.search(r"\d", ex)

    def pen(src):
        if numeric and re.search(r"ws|chars\(|lower\(|words|tokens\(|line", src) and "nums" not in src and "ints(" not in src:
            return 1
        if texty and "nums" in src and "ws" not in src and "line" not in src:
            return 1
        return 0
    cands = [c for _, c in sorted(((pen(c), c) for c in cands), key=lambda x: x[0])]   # stable: generation order kept inside
    pcs = cands[:cap]
    outs = run_cands(pcs, pool, tmpd)
    cls = {}
    for k, o in enumerate(outs):
        cls.setdefault(tuple(o), []).append(k)
    A = sorted(cls.items(), key=lambda kv: (pen(pcs[kv[1][0]]), -len(kv[1]), kv[1][0]))   # plausible source kind, then biggest behaviour class
    items = A
    good = [kv for kv in items if any(kv[0])]          # drop classes that crash/print nothing everywhere
    if good:
        items = good
    nclass = len(items)
    reps = items[:4]
    if len(reps) < 2:
        return {"classes": nclass, "options": [pcs[reps[0][1][0]]] if reps else [], "inputs": [], "outputs": [], "pool_outs": [], "truncated": len(cands) > cap}
    sigs = [kv[0] for kv in reps]
    chosen, sep = [], set()
    pairs = list(itertools.combinations(range(len(reps)), 2))
    for _ in range(2):
        best, bj = None, None
        for j in range(len(pool)):
            if j in chosen:
                continue
            newsep = {(a, b) for a, b in pairs if sigs[a][j] != sigs[b][j]} - sep
            score = (len(newsep), len({s[j] for s in sigs}), -sum(len(s[j]) for s in sigs) - len(pool[j]))
            if best is None or score > best:
                best, bj = score, j
        chosen.append(bj)
        sep |= {(a, b) for a, b in pairs if sigs[a][bj] != sigs[b][bj]}
    # the displayed text keeps original line breaks of the output
    raw = []
    for kv in reps:
        src = pcs[kv[1][0]]
        raw.append(src)
    return {"classes": nclass, "options": raw, "inputs": [pool[j] for j in chosen],
            "outputs": [[sigs[a][j] for j in chosen] for a in range(len(reps))], "truncated": len(cands) > cap,
            "unseparated": len(pairs) - len(sep)}


# ============================================================ commands
def cmd_prompt(a):
    tasks = load_suite(a.suite)
    os.makedirs(V3, exist_ok=True)
    head = ("For each task below choose the ONE solution family (a letter) that fits the task best:\n"
            + "\n".join(f"{l}) {d}" for l, _, d in FAMILIES) + "\n\n"
            "Answer ONLY the letter for every task, nothing else, no explanations, no code. Format:\n"
            "=== task_id ===\n<letter>\n\nTASKS:\n\n")
    body = []
    for tid, t in tasks.items():
        out0 = " ".join(expected(t, t["inputs"][0]).split())
        body.append(f"=== {tid} ===\n{t['statement']}\nExample input: {t['inputs'][0]}\nExpected output: {out0}\n")
    p = paths(a.suite)["round1"]
    open(p, "w", encoding="utf-8").write(head + "\n".join(body))
    print("wrote", p, len(tasks), "tasks")


def parse_letters(text):
    out, cur = {}, None
    for line in text.splitlines():
        line = line.strip()
        m = re.match(r"^===\s*(\S+)\s*===$", line)
        if m:
            cur = m.group(1)
            continue
        if cur and cur not in out and re.fullmatch(r"[A-Za-z]", line):
            out[cur] = line.upper()
    return out


def sections(text):
    """task -> its chunk of the answer file"""
    out, cur, buf = {}, None, []
    for line in text.splitlines():
        m = re.match(r"^===\s*(\S+)\s*===$", line.strip())
        if m:
            if cur:
                out[cur] = "\n".join(buf)
            cur, buf = m.group(1), [line]
        elif cur:
            buf.append(line)
    if cur:
        out[cur] = "\n".join(buf)
    return out


def cmd_choose(a):
    tasks = load_suite(a.suite)
    P = paths(a.suite)
    ans = parse_letters(open(a.answer or P["ans1"], encoding="utf-8").read())
    tmpd = tempfile.mkdtemp(prefix="tmp_", dir=V3)
    state, r2 = {}, []
    try:
        for tid, t in tasks.items():
            if a.task and tid not in a.task:
                continue
            fam = FAM.get(ans.get(tid))
            st = {"letter": ans.get(tid), "family": fam}
            state[tid] = st
            if not fam:
                print(tid, "nofamily", flush=True)
                continue
            n, ok = search(fam, t, tmpd)
            st.update({"candidates": n, "pass": len(ok)})
            if not ok:
                print(tid, fam, n, "nofind", flush=True)
                continue
            q = build_question(ok, t, tmpd)
            st.update({"classes": q["classes"], "options": q["options"], "inputs": q["inputs"], "outputs": q["outputs"],
                       "truncated": q["truncated"], "unseparated": q.get("unseparated", 0)})
            if len(q["options"]) > 1:
                r2.append((tid, t, q))
            print(tid, fam, n, "pass", len(ok), "classes", q["classes"], flush=True)
    finally:
        shutil.rmtree(tmpd, ignore_errors=True)
    json.dump(state, open(P["state"], "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    if r2:
        head = ("For each task below the program is hidden. Several candidate programs reproduce the statement's example; "
                "they differ on other inputs. For every task two new inputs are given and the outputs of options A, B, C, D on them. "
                "Choose the option whose outputs are BOTH correct for the statement (E if no option is correct).\n"
                "Answer ONLY the letter for every task, nothing else. Format:\n=== task_id ===\n<letter>\n\nTASKS:\n\n")
        body = []
        for tid, t, q in r2:
            s = f"=== {tid} ===\n{t['statement']}\nExample input: {t['inputs'][0]}\n"
            for j, inp in enumerate(q["inputs"]):
                s += f"Input {j+1}: {inp}\n"
                for k in range(len(q["options"])):
                    s += f"  {'ABCD'[k]}: {show(q['outputs'][k][j])}\n"
            body.append(s)
        open(P["round2"], "w", encoding="utf-8").write(head + "\n".join(body))
        print("wrote", P["round2"], len(r2), "questions")
    else:
        print("no round 2 needed")


def tok_counter():
    import tiktoken
    enc = tiktoken.get_encoding("o200k_base")
    return lambda s: len(enc.encode(s))


def cmd_eval(a):
    tasks = load_suite(a.suite)
    P = paths(a.suite)
    state = json.load(open(P["state"], encoding="utf-8"))
    t1 = open(P["ans1"], encoding="utf-8").read() if os.path.exists(P["ans1"]) else None
    if a.answer1:
        t1 = open(a.answer1, encoding="utf-8").read()
    if t1 is None:
        sys.exit("round-1 answer file missing")
    L2 = {}
    S2 = {}
    f2 = a.answer2 or P["ans2"]
    if os.path.exists(f2):
        txt2 = open(f2, encoding="utf-8").read()
        L2, S2 = parse_letters(txt2), sections(txt2)
    S1 = sections(t1)
    tc = tok_counter()
    c0f = legacy.rp(os.path.join(RES, f"developer_{a.suite}_step1_c0_batch_deem.json"))
    c0 = {r["task"]: r for r in json.load(open(c0f, encoding="utf-8"))["results"]} if os.path.exists(c0f) else {}
    tmpd = tempfile.mkdtemp(prefix="tmp_", dir=V3)
    rows = []
    try:
        for tid, t in tasks.items():
            st = state.get(tid, {})
            opts = st.get("options", [])
            row = {"task": tid, "letter": st.get("letter"), "family": st.get("family"), "candidates": st.get("candidates"),
                   "pass": st.get("pass"), "classes": st.get("classes"), "question": len(opts) > 1,
                   "tokens_r1": tc(S1.get(tid, f"=== {tid} ===\n")), "tokens_r1_letter": tc(st.get("letter") or ""),
                   "tokens_r2": 0, "choice": None, "program": None}
            if not st.get("family"):
                row["verdict"] = "nofamily"
            elif not st.get("pass"):
                row["verdict"] = "nofind"
            elif len(opts) > 1:
                row["tokens_r2"] = tc(S2.get(tid, f"=== {tid} ===\n")) if tid in S2 else 0
                lt = L2.get(tid)
                row["choice"] = lt
                if lt and lt in "ABCD"[:len(opts)]:
                    row["program"] = opts["ABCD".index(lt)]
                else:
                    row["verdict"] = "nochoice"
            else:
                row["program"] = opts[0]
            if row["program"] is not None:
                row["verdict"] = "solved" if hidden_ok(t, row["program"], tmpd) else "overfit"
            c = c0.get(tid, {})
            row["c0_tokens"] = c.get("completion_tokens")
            row["c0_solved"] = c.get("success")
            row["tokens_answer"] = row["tokens_r1"] + row["tokens_r2"]
            rows.append(row)
            print(tid, row["family"], row["verdict"], row["tokens_r1"], row["tokens_r2"], flush=True)
    finally:
        shutil.rmtree(tmpd, ignore_errors=True)
    solved = [r for r in rows if r["verdict"] == "solved"]
    c0_total = sum(r["c0_tokens"] or 0 for r in rows)
    ans_solved = sum(r["tokens_answer"] for r in solved)
    c0_solved = sum(r["c0_tokens"] or 0 for r in solved)
    rest_c0 = sum(r["c0_tokens"] or 0 for r in rows if r["verdict"] != "solved")
    wasted = sum(r["tokens_answer"] for r in rows if r["verdict"] != "solved")
    summ = {"suite": a.suite, "tasks": len(rows),
            "verdicts": dict(Counter(r["verdict"] for r in rows)),
            "solved": len(solved), "questions_round2": sum(1 for r in rows if r["question"]),
            "tokens_round1_all": sum(r["tokens_r1"] for r in rows), "tokens_round2_all": sum(r["tokens_r2"] for r in rows),
            "on_solved_tasks": {"answer_tokens": ans_solved, "c0_code_tokens": c0_solved,
                                "change_vs_c0": round(ans_solved / c0_solved - 1, 3) if c0_solved else None,
                                "letter_only_tokens_r1": sum(r["tokens_r1_letter"] for r in solved)},
            "estimate_all_tasks": {"c0_total": c0_total, "answers_on_solved_plus_c0_on_rest": ans_solved + rest_c0,
                                   "change_vs_c0": round((ans_solved + rest_c0) / c0_total - 1, 3) if c0_total else None,
                                   "strict_incl_answers_wasted_on_unsolved": ans_solved + rest_c0 + wasted,
                                   "strict_change_vs_c0": round((ans_solved + rest_c0 + wasted) / c0_total - 1, 3) if c0_total else None},
            "note": "tokens: o200k of each task's chunk of the answer file ('=== id ===' header included); C0 = benchmarks/results/" + os.path.basename(c0f)}
    print(json.dumps(summ, ensure_ascii=False, indent=1))
    json.dump({"summary": summ, "rows": rows}, open(P["out"], "w", encoding="utf-8"), ensure_ascii=False, indent=1)


def cmd_dev(a):
    """development check: one family on given tasks of suite 40 (statement example only, first passing candidate)"""
    import time
    tasks = load_suite(a.suite)
    ids = a.task or list(tasks)
    fams = [a.family] if a.family else list(SEARCH)
    tmpd = tempfile.mkdtemp(prefix="tmp_", dir=V3)
    try:
        for tid in ids:
            for fam in fams:
                t0 = time.time()
                n, ok = search(fam, tasks[tid], tmpd)
                good = [c for c in ok[:25] if hidden_ok(tasks[tid], c, tmpd)]
                v = "-" if not ok else ("SOLVED" if good and ok[0] in good else ("some-good" if good else "overfit"))
                print(f"{tid:20} {fam:9} cands={n:5} pass={len(ok):4} good25={len(good):3} {v:9} {time.time()-t0:5.1f}s",
                      (ok[0] if ok else "")[:120].replace("\n", " "), flush=True)
    finally:
        shutil.rmtree(tmpd, ignore_errors=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["prompt", "choose", "eval", "dev", "count"])
    ap.add_argument("--suite", default="fresh", choices=list(SUITES))
    ap.add_argument("--answer")
    ap.add_argument("--answer1")
    ap.add_argument("--answer2")
    ap.add_argument("--family")
    ap.add_argument("--task", nargs="*")
    a = ap.parse_args()
    if a.cmd == "count":
        tasks = load_suite(a.suite)
        for fam in SEARCH:
            ns = [len(set(SEARCH[fam](mine(t)))) for t in tasks.values()]
            print(fam, min(ns), max(ns))
    else:
        {"prompt": cmd_prompt, "choose": cmd_choose, "eval": cmd_eval, "dev": cmd_dev}[a.cmd](a)
