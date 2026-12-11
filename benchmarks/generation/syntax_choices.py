"""Token cost of alternative spellings of the same construct (drove the Deem syntax design).
usage: py -3.12 benchmarks/generation/syntax_choices.py  -> prints groups sorted by mean tokens over 4 tokenizers"""
import tiktoken
from tokenizers import Tokenizer
T = {"cl100k": tiktoken.get_encoding("cl100k_base").encode, "o200k": tiktoken.get_encoding("o200k_base").encode}
for n, r in [("qwen", "Qwen/Qwen2.5-Coder-7B-Instruct"), ("dsv3", "deepseek-ai/DeepSeek-V3")]:
    t = Tokenizer.from_pretrained(r); T[n] = (lambda t: lambda s: t.encode(s, add_special_tokens=False).ids)(t)
def c(s): return sum(len(f(s)) for f in T.values())/len(T)
groups = {
 "types": [r"f(a:int,b:float):str=", r"f(a:i,b:f):s=", r"f(a:Int,b:Float):Str="],
 "foreach": [r"@x:xs{s+=x}", r"for x in xs{s+=x}", r"xs@x{s+=x}", r"@(x:xs){s+=x}"],
 "range": [r"@i:0..n{s+=i}", r"for i in 0..n{s+=i}"],
 "while": [r"@i<n{i+=1}", r"while i<n{i+=1}"],
 "return": [r"n<2?^n;", r"n<2?return n;"],
 "lambda": [r"\x->x*2", r"|x|x*2", r"x=>x*2", r"\x.x*2", r"\x:x*2"],
 "lambda2": [r"\a,b->a+b", r"|a,b|a+b", r"(a,b)=>a+b"],
 "map": [r"xs|:_*2", r"xs|:x*2", r"[x*2 for x in xs]", r"xs.map(x=>x*2)", r"map(xs,\x->x*2)"],
 "filter_sum": [r"xs|?_%2==0|:_*_|sum", r"sum(x*x for x in xs if x%2==0)", r"xs|?x%2==0|:x*x|sum"],
 "cond": [r"x>10?x*2:x", r"x*2 if x>10 else x", r"if x>10{x*2}else{x}"],
 "fallback": [r"m[k]??0", r"m.get(k,0)", r"try{m[k]}catch{0}"],
 "map_lit": [r'["a":1,"b":2]', r'{"a":1,"b":2}'],
 "struct": [r"P{x:float,y:float}", r"struct P{x:float,y:float}"],
 "import": [r'#"util.deem"', r'use "util.deem"', r"import util", r"#util"],
 "interp": [r'print("n={n} s={s}")', r'print("n="+str(n)+" s="+str(s))'],
 "bools": [r"x=true;y=false", r"x=T;y=F", r"x=1b;y=0b"],
}
for g, alts in groups.items():
    print(f"[{g}]")
    for a in sorted(alts, key=c): print(f"  {c(a):5.2f}  {a}")
