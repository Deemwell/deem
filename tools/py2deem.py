"""Python -> Deem translator (subset). Purpose: generate Deem training/few-shot
corpora from existing Python and give models a bridge from the language they know.

usage: py -3.12 tools/py2deem.py file.py            -> Deem on stdout
       py -3.12 tools/py2deem.py --eval              -> translate+run benchmarks' Python programs, report coverage

Supported: functions, return, assignment (incl. tuple swap of names), augmented
assignment, if/elif/else, for over range/list/enumerate/dict, while, break,
continue, print, list/dict literals and comprehensions, f-strings, slicing,
common builtins and str/list/dict methods, @dataclass -> struct, json.loads.
Anything else raises Unsupported with the line number.
"""
import ast
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
Deem = os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")


class Unsupported(Exception):
    pass


BIN = {ast.Add: "+", ast.Sub: "-", ast.Mult: "*", ast.FloorDiv: "/", ast.Mod: "%", ast.Pow: "**"}
CMP = {ast.Eq: "==", ast.NotEq: "!=", ast.Lt: "<", ast.LtE: "<=", ast.Gt: ">", ast.GtE: ">="}
FUNC_MAP = {"len": "len", "sum": "sum", "min": "min", "max": "max", "abs": "abs", "str": "str", "int": "int", "float": "float", "sorted": "sort", "print": "print", "round": "round", "bool": "bool", "ord": "ord", "chr": "chr", "reversed": "rev"}
METH = {"upper": "upper", "lower": "lower", "strip": "trim", "split": "split", "replace": "replace", "startswith": "starts", "endswith": "ends", "keys": "keys", "values": "vals", "find": "find", "index": "find", "count": None}


class T:
    def __init__(self):
        self.structs = set()
        self.hole_var = None  # comprehension variable renamed to `_`

    def name(self, n):
        if self.hole_var and n == self.hole_var:
            return "_"
        return {"True": "true", "False": "false"}.get(n, n)

    # ---------------------------------------------------------- expressions
    def e(self, x, top=False):
        m = getattr(self, "e_" + type(x).__name__, None)
        if not m:
            raise Unsupported(f"line {getattr(x, 'lineno', '?')}: expression {type(x).__name__}")
        s = m(x)
        return s if top else s

    def e_Constant(self, x):
        v = x.value
        if isinstance(v, bool):
            return "true" if v else "false"
        if v is None:
            raise Unsupported(f"line {x.lineno}: None")
        if isinstance(v, (int, float)):
            return repr(v)
        if isinstance(v, str):
            if ('"' in v or "{" in v) and "'" not in v and "\n" not in v:
                return "'" + v.replace("\\", "\\\\") + "'"
            return '"' + v.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t").replace("{", "\\{").replace("}", "\\}") + '"'
        raise Unsupported(f"line {x.lineno}: constant {v!r}")

    def e_Name(self, x):
        return self.name(x.id)

    def e_BinOp(self, x):
        if isinstance(x.op, ast.Div):
            return f"float({self.e(x.left)})/float({self.e(x.right)})"
        if type(x.op) not in BIN:
            raise Unsupported(f"line {x.lineno}: operator {type(x.op).__name__}")
        if isinstance(x.op, ast.Mod) and isinstance(x.left, ast.Constant) and isinstance(x.left.value, str):
            raise Unsupported(f"line {x.lineno}: %-formatting")
        return f"({self.e(x.left)}{BIN[type(x.op)]}{self.e(x.right)})"

    def e_UnaryOp(self, x):
        op = {ast.USub: "-", ast.Not: "!", ast.UAdd: ""}.get(type(x.op))
        if op is None:
            raise Unsupported(f"line {x.lineno}: unary op")
        return f"{op}({self.e(x.operand)})"

    def e_BoolOp(self, x):
        op = "&&" if isinstance(x.op, ast.And) else "||"
        return "(" + op.join(self.e(v) for v in x.values) + ")"

    def e_Compare(self, x):
        parts = []
        left = x.left
        for op, right in zip(x.ops, x.comparators):
            if isinstance(op, ast.In):
                parts.append(f"contains({self.e(right)},{self.e(left)})")
            elif isinstance(op, ast.NotIn):
                parts.append(f"!contains({self.e(right)},{self.e(left)})")
            elif type(op) in CMP:
                parts.append(f"{self.e(left)}{CMP[type(op)]}{self.e(right)}")
            else:
                raise Unsupported(f"line {x.lineno}: comparison {type(op).__name__}")
            left = right
        return "(" + "&&".join(parts) + ")"

    def e_IfExp(self, x):
        return f"({self.e(x.test)}?{self.e(x.body)}:{self.e(x.orelse)})"

    def e_List(self, x):
        return "[" + ",".join(self.e(v) for v in x.elts) + "]"

    def e_Tuple(self, x):
        raise Unsupported(f"line {x.lineno}: tuples")

    def e_Dict(self, x):
        if not x.keys:
            return "[:]"
        return "[" + ",".join(f"{self.e(k)}:{self.e(v)}" for k, v in zip(x.keys, x.values)) + "]"

    def e_Subscript(self, x):
        if isinstance(x.slice, ast.Slice):
            sl = x.slice
            if sl.step is not None:
                if isinstance(sl.step, ast.UnaryOp) and isinstance(sl.step.op, ast.USub) and sl.lower is None and sl.upper is None:
                    return f"rev({self.e(x.value)})"
                raise Unsupported(f"line {x.lineno}: slice step")
            lo = self.e(sl.lower) if sl.lower else "0"
            hi = self.e(sl.upper) if sl.upper else f"len({self.e(x.value)})"
            return f"{self.e(x.value)}[{lo}..{hi}]"
        return f"{self.e(x.value)}[{self.e(x.slice)}]"

    def e_Attribute(self, x):
        return f"{self.e(x.value)}.{x.attr}"

    def e_JoinedStr(self, x):
        out = '"'
        for v in x.values:
            if isinstance(v, ast.Constant):
                out += v.value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("{", "\\{").replace("}", "\\}")
            else:
                if v.format_spec is not None:
                    raise Unsupported(f"line {x.lineno}: f-string format spec")
                out += "{" + self.e(v.value) + "}"
        return out + '"'

    def comp(self, x, body):
        if len(x.generators) != 1:
            raise Unsupported(f"line {x.lineno}: nested comprehension")
        g = x.generators[0]
        if not isinstance(g.target, ast.Name):
            raise Unsupported(f"line {x.lineno}: comprehension target")
        it = self.iterable(g.iter)
        saved = self.hole_var
        self.hole_var = g.target.id
        s = f"({it}"
        for cond in g.ifs:
            s += f"|?{self.e(cond)}"
        if body is not None:
            s += f"|:{self.e(body)}"
        self.hole_var = saved
        return s + ")"

    def e_ListComp(self, x):
        g = x.generators[0]
        ident = isinstance(x.elt, ast.Name) and isinstance(g.target, ast.Name) and x.elt.id == g.target.id
        return self.comp(x, None if ident else x.elt)

    def e_GeneratorExp(self, x):
        return self.e_ListComp(x)

    def iterable(self, it):
        if isinstance(it, ast.Call) and isinstance(it.func, ast.Name) and it.func.id == "range":
            a = [self.e(v) for v in it.args]
            if len(a) == 1:
                return f"0..{a[0]}"
            if len(a) == 2:
                return f"{a[0]}..{a[1]}"
            raise Unsupported(f"line {it.lineno}: range with step")
        return self.e(it)

    def e_Lambda(self, x):
        ps = ",".join(a.arg for a in x.args.args)
        return f"(\\{ps}.{self.e(x.body)})"

    def e_Call(self, x):
        if x.keywords and not (isinstance(x.func, ast.Name) and x.func.id in ("sorted", "max", "min")):
            raise Unsupported(f"line {x.lineno}: keyword arguments")
        f = x.func
        args = [self.e(a) for a in x.args]
        if isinstance(f, ast.Name):
            if f.id == "range":
                return self.iterable(x)
            if f.id == "list" and len(x.args) == 1:
                return f"iterarr({args[0]})" if False else self.iterable(x.args[0])
            if f.id in ("sorted", "max", "min") and x.keywords:
                key = next((k for k in x.keywords if k.arg == "key"), None)
                if key is None:
                    raise Unsupported(f"line {x.lineno}: keyword arguments")
                rev = next((k for k in x.keywords if k.arg == "reverse"), None)
                if rev:
                    raise Unsupported(f"line {x.lineno}: reverse=")
                k = self.e(key.value)
                if f.id == "sorted":
                    return f"sortby({args[0]},{k})"
                if f.id == "max":
                    return f"rev(sortby({args[0]},{k}))[0]"
                return f"sortby({args[0]},{k})[0]"
            if f.id in self.structs:
                return f"{f.id}({','.join(args)})"
            if f.id == "enumerate":
                raise Unsupported(f"line {x.lineno}: enumerate outside for")
            if f.id == "print" and not args:
                return "print()"
            return f"{FUNC_MAP.get(f.id, f.id)}({','.join(args)})"
        if isinstance(f, ast.Attribute):
            obj = self.e(f.value)
            if isinstance(f.value, ast.Name) and f.value.id == "math":
                return f"{ {'sqrt': 'sqrt', 'floor': 'floor', 'ceil': 'ceil', 'sin': 'sin', 'cos': 'cos', 'exp': 'exp', 'log': 'log'}.get(f.attr, f.attr)}({','.join(args)})"
            if isinstance(f.value, ast.Name) and f.value.id == "json" and f.attr == "loads":
                return f"json({args[0]})"
            if f.attr == "join":
                return f"join({args[0]},{obj})"
            if f.attr == "get" and len(args) == 2:
                return f"({obj}[{args[0]}]??{args[1]})"
            if f.attr == "split" and not args:
                return f'split({obj},"")'
            if f.attr in METH and METH[f.attr]:
                return f"{METH[f.attr]}({','.join([obj] + args)})"
            raise Unsupported(f"line {x.lineno}: method .{f.attr}()")
        raise Unsupported(f"line {x.lineno}: call")

    # ----------------------------------------------------------- statements
    def body(self, stmts):
        out = []
        for s in stmts:
            r = self.s(s)
            if r:
                out.append(r)
        return " ".join(out)

    def s(self, x):
        m = getattr(self, "s_" + type(x).__name__, None)
        if not m:
            raise Unsupported(f"line {x.lineno}: statement {type(x).__name__}")
        return m(x)

    def s_Import(self, x):
        return ""

    def s_ImportFrom(self, x):
        return ""

    def s_Pass(self, x):
        return ""

    def s_Expr(self, x):
        if isinstance(x.value, ast.Constant) and isinstance(x.value.value, str):
            return ""  # docstring
        if isinstance(x.value, ast.Call) and isinstance(x.value.func, ast.Attribute) and x.value.func.attr == "append":
            return f"{self.e(x.value.func.value)}+=[{self.e(x.value.args[0])}]"
        if isinstance(x.value, ast.Call) and isinstance(x.value.func, ast.Attribute) and x.value.func.attr == "extend":
            return f"{self.e(x.value.func.value)}+={self.e(x.value.args[0])}"
        if isinstance(x.value, ast.Call) and isinstance(x.value.func, ast.Attribute) and x.value.func.attr == "add":
            return f"{self.e(x.value.func.value)}[{self.e(x.value.args[0])}]=true"
        if isinstance(x.value, ast.Call) and isinstance(x.value.func, ast.Attribute) and x.value.func.attr == "sort":
            return f"{self.e(x.value.func.value)}=sort({self.e(x.value.func.value)})"
        return self.e(x.value)

    def s_Assign(self, x):
        if len(x.targets) > 1:
            v = self.e(x.value)
            return " ".join(f"{self.e(tg)}={v}" for tg in x.targets)
        t = x.targets[0]
        if isinstance(t, ast.Tuple):
            if isinstance(x.value, ast.Tuple) and len(t.elts) == len(x.value.elts):
                tmps = [f"__t{i}" for i in range(len(t.elts))]
                pre = " ".join(f"{tmp}={self.e(v)}" for tmp, v in zip(tmps, x.value.elts))
                post = " ".join(f"{self.e(tg)}={tmp}" for tg, tmp in zip(t.elts, tmps))
                return pre + " " + post
            raise Unsupported(f"line {x.lineno}: tuple unpacking")
        if isinstance(x.value, ast.Call) and isinstance(x.value.func, ast.Name) and x.value.func.id == "set" and not x.value.args:
            return f"{self.e(t)}=[:]"
        return f"{self.e(t)}={self.e(x.value)}"

    def s_AnnAssign(self, x):
        return f"{self.e(x.target)}={self.e(x.value)}"

    def s_AugAssign(self, x):
        if isinstance(x.op, ast.Div):
            return f"{self.e(x.target)}=float({self.e(x.target)})/float({self.e(x.value)})"
        return f"{self.e(x.target)}{BIN[type(x.op)]}={self.e(x.value)}"

    def s_Return(self, x):
        return "^" + (self.e(x.value) if x.value else "") + ";"

    def s_Break(self, x):
        return "@^"

    def s_Continue(self, x):
        return "@>"

    def s_If(self, x):
        s = f"{self.e(x.test)}?{{{self.body(x.body)}}}"
        if x.orelse:
            s += f":{{{self.body(x.orelse)}}}"
        return s

    def s_While(self, x):
        return f"@{self.e(x.test)}{{{self.body(x.body)}}}"

    def s_For(self, x):
        it = x.iter
        if isinstance(it, ast.Call) and isinstance(it.func, ast.Name) and it.func.id == "enumerate":
            if not (isinstance(x.target, ast.Tuple) and len(x.target.elts) == 2):
                raise Unsupported(f"line {x.lineno}: enumerate target")
            i, v = x.target.elts
            return f"@{i.id},{v.id}:{self.e(it.args[0])}{{{self.body(x.body)}}}"
        if isinstance(it, ast.Call) and isinstance(it.func, ast.Attribute) and it.func.attr == "items" and isinstance(x.target, ast.Tuple):
            k, v = x.target.elts
            return f"@{k.id}:{self.e(it.func.value)}{{{v.id}={self.e(it.func.value)}[{k.id}] {self.body(x.body)}}}"
        if not isinstance(x.target, ast.Name):
            raise Unsupported(f"line {x.lineno}: for target")
        if isinstance(it, ast.Call) and isinstance(it.func, ast.Name) and it.func.id == "range" and len(it.args) == 3:
            a, b, st = (self.e(v) for v in it.args)
            if not (isinstance(it.args[2], ast.Constant) and isinstance(it.args[2].value, int) and it.args[2].value > 0):
                raise Unsupported(f"line {x.lineno}: range step must be a positive constant")
            k = "__k" + str(x.lineno)
            return f"@{k}:0..<(({b})-({a})+{st}-1)/{st}{{{x.target.id}={a}+{k}*{st} {self.body(x.body)}}}"
        return f"@{x.target.id}:{self.iterable(it)}{{{self.body(x.body)}}}"

    def s_FunctionDef(self, x):
        if x.decorator_list:
            raise Unsupported(f"line {x.lineno}: decorators")
        ps = ",".join(a.arg for a in x.args.args)
        b = x.body
        if len(b) == 1 and isinstance(b[0], ast.Return) and b[0].value is not None:
            return f"{x.name}({ps})={self.e(b[0].value)}"
        return f"{x.name}({ps})={{{self.body(b)}}}"

    def s_ClassDef(self, x):
        if not any(isinstance(d, ast.Name) and d.id == "dataclass" for d in x.decorator_list):
            raise Unsupported(f"line {x.lineno}: classes (only @dataclass)")
        tmap = {"int": "int", "float": "float", "str": "str", "bool": "bool"}
        fields = []
        for st in x.body:
            if isinstance(st, ast.AnnAssign) and isinstance(st.target, ast.Name):
                ann = st.annotation.id if isinstance(st.annotation, ast.Name) else None
                if ann not in tmap:
                    raise Unsupported(f"line {st.lineno}: field type")
                fields.append(f"{st.target.id}:{tmap[ann]}")
        self.structs.add(x.name)
        return f"{x.name}{{{','.join(fields)}}}"


def translate(src):
    tree = ast.parse(src)
    t = T()
    lines = [t.s(s) for s in tree.body]
    return "\n".join(l for l in lines if l) + "\n"


def run(cmd, cwd):
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=120, cwd=cwd)
    return r.returncode, r.stdout.replace("\r\n", "\n")


def evaluate():
    sys.path.insert(0, os.path.join(ROOT, "benchmarks", "generation"))
    from tasks import TASKS
    srcs = {k: v["py"] for k, v in TASKS.items()}
    ex = os.path.join(ROOT, "benchmarks", "execution", "tasks")
    for t in sorted(os.listdir(ex)):
        srcs["exec_" + t] = open(os.path.join(ex, t, "prog.py"), encoding="utf-8").read()
    ok = 0
    d = tempfile.mkdtemp(prefix="py2deem_")
    for name, src in srcs.items():
        try:
            deem = translate(src)
        except (Unsupported, SyntaxError) as e:
            print(f"{name:<20} unsupported: {e}")
            continue
        p = os.path.join(d, name + ".deem")
        q = os.path.join(d, name + ".py")
        open(p, "w", encoding="utf-8").write(deem)
        open(q, "w", encoding="utf-8").write(src)
        rc1, o1 = run([sys.executable, q], d)
        rc2, o2 = run([Deem, "fix", "--write", p], d)
        rc2, o2 = run([Deem, "run", p], d)
        same = rc2 == 0 and o1.replace("'", '"').strip() == o2.strip()
        ok += same
        print(f"{name:<20} {'OK' if same else 'DIFF' if rc2 == 0 else 'ERROR'}")
    print(f"translated and equivalent: {ok}/{len(srcs)}")


if __name__ == "__main__":
    if "--eval" in sys.argv:
        evaluate()
    else:
        print(translate(open(sys.argv[1], encoding="utf-8").read()), end="")
