# Generates the compile-error test cases: first line `// expect: CODE`.
import os
cases = {
    "int_float": ("E0302", "x=[1] y=2.5 print(x+y)"),
    "unknown_var": ("E0402", "print(lenght)"),
    "unknown_fn": ("E0401", "print(foo(1))"),
    "chained_cmp": ("E0203", "print(1<2<3)"),
    "unicode": ("E0101", "x←1"),
    "arity": ("E0303", "f(a,b)=a+b print(f(1))"),
    "capture_assign": ("E0412", "f(k)={n=k g=\\x.{n=x} g(1)} f(1)"),
    "no_field": ("E0313", "P{x:int} p=P(1) print(p.y)"),
    "break_outside": ("E0415", "@^"),
    "ret_mismatch": ("E0314", "f(x)=x>0?1:[2] print(f(1))"),
    "missing_body": ("E0201", "f(x)="),
    "str_plus_int": ("E0302", "s=\"n=\"+5"),
    "call_with_space": ("E0420", "f(x)=x f (2)"),
    "python_habit": ("E0201", "def f(x): return x"),
    "iterate_int": ("E0311", "x=5 @i:x{print(i)}"),
    "nonconst_global": ("E0402", "k=0 k+=1 f()=kk print(f())"),
    "unclosed_block": ("E0211", "f(x)={x+1"),
    "bad_lambda": ("E0212", "g=\\x x*2"),
    "unknown_type": ("E0301", "f(x:i64)=x print(f(1))"),
    "multi_assign_count": ("E0214", "a,b=1,2,3"),
}
here = os.path.dirname(os.path.abspath(__file__))
for name, (code, src) in cases.items():
    with open(os.path.join(here, name + ".deem"), "w", encoding="utf-8", newline="\n") as f:
        f.write(f"// expect: {code}\n{src}\n")
print(len(cases), "cases")
