//! Semantic analysis + type inference.
//!
//! * Unification over a global substitution (`types::Subst`), in the spirit of
//!   Hindley–Milner, plus **deferred constraints** for overloaded operations
//!   (indexing, iteration, `len`, operators…) that are solved once enough is known.
//! * Functions without annotations are **templates**: every call with a new
//!   combination of argument types creates a monomorphic *instance*. The IR is
//!   therefore fully monomorphic, which is what makes native compilation easy.
//! * Name resolution, closure captures, declaration-vs-assignment are decided
//!   here and recorded in per-instance side tables consumed by `lower`.

use crate::ast::*;
use crate::builtins::Builtin;
use crate::diag::{Diag, Span};
use crate::types::{Subst, Type};
use std::collections::{HashMap, HashSet};

pub type InstId = u32;
pub type VarId = u32;

#[derive(Clone, Debug, PartialEq)]
pub enum InstKind {
    Main,
    Func(usize),
    Lambda { expr: ExprId, parent: InstId },
}

#[derive(Clone, Debug)]
pub enum NameRes {
    Local(VarId),
    Global(u32),
    FuncValue(InstId),
    Pi,
}

#[derive(Clone, Debug)]
pub enum CallTarget {
    Builtin(Builtin),
    Inst(InstId),
    Ctor(u32),
    Indirect,
}

#[derive(Clone, Debug)]
pub enum AssignRes {
    Declare(VarId),
    Local(VarId),
    Global(u32),
    Place,
}

#[derive(Clone, Debug)]
pub struct VarInfo {
    pub name: String,
    pub ty: Type,
    pub captured: bool,
}

#[derive(Clone, Debug)]
pub struct Instance {
    pub kind: InstKind,
    pub name: String,
    pub params: Vec<VarId>,
    /// (variable in the parent instance, local variable here)
    pub captures: Vec<(VarId, VarId)>,
    pub ret: Type,
    pub vars: Vec<VarInfo>,
    pub types: HashMap<ExprId, Type>,
    pub names: HashMap<ExprId, NameRes>,
    pub calls: HashMap<ExprId, CallTarget>,
    pub ufcs: HashSet<ExprId>,
    pub assigns: HashMap<ExprId, AssignRes>,
    pub lambdas: HashMap<ExprId, InstId>,
    /// `xs|?c?a:b` whose branches are values, not conditions: it is a map
    pub filter_as_map: HashSet<ExprId>,
    pub loops: HashMap<ExprId, (Option<VarId>, VarId)>,
    pub canonical: InstId,
    pub dry: bool,
    /// the body can end without a value although `^v` returns one: reaching the end is a runtime error
    pub falls_off: bool,
}

#[derive(Clone, Debug)]
pub struct StructInfo {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

#[derive(Clone, Debug)]
pub struct GlobalInfo {
    pub name: String,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub struct HoleInfo {
    pub span: Span,
    pub name: Option<String>,
    pub expected: String,
    /// variables in scope whose type fits
    pub locals: Vec<String>,
    /// functions whose result type fits (name + signature)
    pub functions: Vec<String>,
}

pub struct TypedProgram {
    pub holes: Vec<HoleInfo>,
    pub insts: Vec<Instance>,
    pub structs: Vec<StructInfo>,
    pub globals: Vec<GlobalInfo>,
    pub main: InstId,
    pub func_names: Vec<String>,
}

impl TypedProgram {
    pub fn struct_names(&self) -> Vec<String> {
        self.structs.iter().map(|s| s.name.clone()).collect()
    }
}

#[derive(Clone, Debug)]
enum Cons {
    Arith(Type, Span),
    Add(Type, Span),
    Ord(Type, Span),
    Index { coll: Type, idx: Type, out: Type, span: Span, lit: Option<i64> },
    Field { base: Type, name: String, out: Type, span: Span },
    Iter { coll: Type, elem: Type, span: Span },
    Len(Type, Span),
    /// `join(xs,sep)`: any sequence, also a record (its items are shown as text)
    Joinable(Type, Span),
    Conv { to: &'static str, src: Type, span: Span },
    MapKey(Type, Span),
    Contains { coll: Type, item: Type, span: Span },
    SeqLike(Type, Span),
    /// value used as a condition: bool, number (!=0), str/array/map (non-empty)
    Truthy(Type, Span),
}

struct Ctx {
    inst: InstId,
    scopes: Vec<HashMap<String, VarId>>,
    loop_depth: u32,
    ret: Type,
    is_main: bool,
    /// Index of the enclosing ctx for lambdas (captures are looked up there).
    parent: Option<usize>,
    dry: bool,
}

pub struct Checker<'a> {
    funcs: Vec<&'a FuncDef>,
    func_by_name: HashMap<String, usize>,
    structs: Vec<StructInfo>,
    struct_by_name: HashMap<String, u32>,
    globals: Vec<GlobalInfo>,
    global_by_name: HashMap<String, u32>,
    top_names: HashSet<String>,
    pub sub: Subst,
    insts: Vec<Instance>,
    memo: HashMap<(usize, Vec<Type>), InstId>,
    stack: Vec<Ctx>,
    cons: Vec<(Cons, bool)>,
    instantiated: HashSet<usize>,
    holes: Vec<(Span, Option<String>, Type, Vec<(String, Type)>)>,
    /// type of each top-level variable cell that functions change (`deem__sget(k)`)
    state_ty: HashMap<i64, Type>,
}

type R<T> = Result<T, Diag>;

/// Optimal-string-alignment distance (Levenshtein + adjacent transpositions = 1),
/// so that typos like `lne`→`len` rank above unrelated names.
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for i in 0..=n {
        d[i][0] = i;
    }
    for j in 0..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

fn keyword_hint(n: &str) -> Option<&'static str> {
    Some(match n {
        "def" | "fn" | "func" | "function" => "Deem has no keywords: define functions as `name(a,b)=body`",
        "return" => "return early with `^value`; otherwise the last expression is the result",
        "if" | "else" | "elif" | "then" => "conditions are expressions: `cond?then:else`",
        "for" | "while" | "loop" | "in" => "loops: `@x:xs{..}`, `@i:0..n{..}`, `@cond{..}`",
        "break" => "use `@^` to break out of a loop",
        "continue" => "use `@>` to continue with the next iteration",
        "range" => "use a range literal: `0..<n` (end excluded) or `1..n` (end included)",
        "None" | "null" | "nil" => "Deem v0.1 has no null; use `??` to provide a fallback value",
        "True" | "False" => "boolean literals are lowercase: `true` / `false`",
        "let" | "var" | "const" => "declare a variable simply with `x=value`",
        "import" | "use" | "include" => "import a module with `#name`",
        "lambda" => "lambdas are written `\\x.body`",
        "append" => "add an element with `push(xs,v)` or `xs+=[v]`",
        _ => return None,
    })
}

impl<'a> Checker<'a> {
    fn ctx(&mut self) -> &mut Ctx {
        self.stack.last_mut().unwrap()
    }
    fn cur(&mut self) -> &mut Instance {
        let i = self.stack.last().unwrap().inst;
        &mut self.insts[i as usize]
    }
    fn snames(&self) -> Vec<String> {
        self.structs.iter().map(|s| s.name.clone()).collect()
    }
    fn show(&self, t: &Type) -> String {
        self.sub.resolve(t).display(&self.snames())
    }
    fn record(&mut self, e: &Expr, t: &Type) {
        let t = t.clone();
        self.cur().types.insert(e.id, t);
    }
    fn push_cons(&mut self, c: Cons) {
        let dry = self.stack.last().map(|c| c.dry).unwrap_or(false);
        self.cons.push((c, dry));
    }
    fn unify_or(&mut self, a: &Type, b: &Type, mk: impl FnOnce(&Self) -> Diag) -> R<()> {
        if self.sub.unify(a, b).is_err() {
            return Err(mk(self));
        }
        Ok(())
    }
    fn new_var(&mut self, name: &str, ty: Type) -> VarId {
        let inst = self.cur();
        inst.vars.push(VarInfo { name: name.to_string(), ty, captured: false });
        (inst.vars.len() - 1) as VarId
    }
    fn declare(&mut self, name: &str, ty: Type) -> VarId {
        let v = self.new_var(name, ty);
        self.ctx().scopes.last_mut().unwrap().insert(name.to_string(), v);
        v
    }

    fn type_of_ast(&mut self, t: &TypeAst) -> R<Type> {
        Ok(match t {
            TypeAst::Name(n, sp) => match n.as_str() {
                "int" => Type::Int,
                "float" => Type::Float,
                "bool" => Type::Bool,
                "str" => Type::Str,
                "unit" => Type::Unit,
                "any" => Type::Any,
                "range" => Type::Range,
                _ => match self.struct_by_name.get(n) {
                    Some(&i) => Type::Struct(i),
                    None => {
                        let mut d = Diag::new("E0301", format!("unknown type `{}`", n), *sp)
                            .hint("built-in types: int float bool str unit any range [T] [K:V] (A)->R, or a struct name");
                        if matches!(n.as_str(), "i64" | "integer" | "Int" | "i32") {
                            d = d.hint("write `int`");
                        } else if matches!(n.as_str(), "f64" | "double" | "Float" | "number") {
                            d = d.hint("write `float`");
                        } else if matches!(n.as_str(), "string" | "String" | "Str") {
                            d = d.hint("write `str`");
                        }
                        return Err(d);
                    }
                },
            },
            TypeAst::Array(e) => Type::arr(self.type_of_ast(e)?),
            TypeAst::Map(k, v) => Type::Map(Box::new(self.type_of_ast(k)?), Box::new(self.type_of_ast(v)?)),
            TypeAst::Func(ps, r) => {
                let mut v = Vec::new();
                for p in ps {
                    v.push(self.type_of_ast(p)?);
                }
                Type::Func(v, Box::new(self.type_of_ast(r)?))
            }
        })
    }

    /// Name of the element variable of a `|:` / `|?` body: `_`, unless the body never
    /// uses `_` and mentions exactly one name that is defined nowhere — then that name
    /// is the element (`0..n|:i*i` ≡ `0..n|:_*_`). Otherwise it would only be an error.
    fn elem_name(&self, body: &Expr) -> String {
        fn walk(e: &Expr, hole: &mut bool, names: &mut Vec<String>, assigned: &mut Vec<String>) {
            match &e.kind {
                ExprKind::Hole => *hole = true,
                ExprKind::Name(n) => names.push(n.clone()),
                // a nested `|:` binds its own `_`; only its collection belongs to us
                ExprKind::MapPipe(xs, _) | ExprKind::FilterPipe(xs, _) => walk(xs, hole, names, assigned),
                ExprKind::Lambda(ps, b) => {
                    assigned.extend(ps.iter().map(|p| p.name.clone()));
                    walk(b, hole, names, assigned)
                }
                ExprKind::For { idx, var, iter, body } => {
                    assigned.push(var.clone());
                    assigned.extend(idx.clone());
                    walk(iter, hole, names, assigned);
                    walk(body, hole, names, assigned)
                }
                ExprKind::Call { callee, args, .. } => {
                    if !matches!(callee.kind, ExprKind::Name(_)) {
                        walk(callee, hole, names, assigned);
                    }
                    args.iter().for_each(|a| walk(a, hole, names, assigned));
                }
                ExprKind::Block(ss) => {
                    for s in ss {
                        match s {
                            Stmt::Expr(x) => walk(x, hole, names, assigned),
                            Stmt::Assign { target, value, .. } => {
                                if let ExprKind::Name(n) = &target.kind {
                                    assigned.push(n.clone());
                                }
                                walk(target, hole, names, assigned);
                                walk(value, hole, names, assigned)
                            }
                        }
                    }
                }
                _ => e.children().into_iter().for_each(|c| walk(c, hole, names, assigned)),
            }
        }
        let (mut hole, mut names, mut assigned) = (false, Vec::new(), Vec::new());
        walk(body, &mut hole, &mut names, &mut assigned);
        if hole {
            return "_".into();
        }
        let visible = |n: &str| {
            self.stack.iter().any(|c| c.scopes.iter().any(|s| s.contains_key(n)))
                || self.global_by_name.contains_key(n)
                || self.func_by_name.contains_key(n)
                || self.struct_by_name.contains_key(n)
                || Builtin::from_name(n).is_some()
                || n == "pi"
        };
        let mut free: Vec<String> = names.into_iter().filter(|n| !visible(n) && !assigned.contains(n)).collect();
        free.dedup();
        free.sort();
        free.dedup();
        if free.len() == 1 {
            free.pop().unwrap()
        } else {
            "_".into()
        }
    }

    // ------------------------------------------------------------ lookups
    /// Look up a local variable visible from the current ctx (following lambda parents and creating captures).
    fn lookup_local(&mut self, name: &str) -> Option<VarId> {
        let idx = self.stack.len() - 1;
        self.lookup_in(idx, name)
    }
    fn lookup_in(&mut self, ci: usize, name: &str) -> Option<VarId> {
        for s in self.stack[ci].scopes.iter().rev() {
            if let Some(&v) = s.get(name) {
                return Some(v);
            }
        }
        let parent = self.stack[ci].parent?;
        let pv = self.lookup_in(parent, name)?;
        // create a capture in ctx ci
        let pinst = self.stack[parent].inst as usize;
        let ty = self.insts[pinst].vars[pv as usize].ty.clone();
        let inst = self.stack[ci].inst as usize;
        self.insts[inst].vars.push(VarInfo { name: name.to_string(), ty, captured: true });
        let cv = (self.insts[inst].vars.len() - 1) as VarId;
        self.insts[inst].captures.push((pv, cv));
        self.stack[ci].scopes[0].insert(name.to_string(), cv);
        Some(cv)
    }

    fn suggest_name(&self, name: &str) -> Option<String> {
        let mut cands: Vec<String> = Vec::new();
        for c in self.stack.iter() {
            for s in &c.scopes {
                cands.extend(s.keys().cloned());
            }
        }
        cands.extend(self.func_by_name.keys().cloned());
        cands.extend(self.global_by_name.keys().cloned());
        cands.extend(crate::builtins::ALL.iter().map(|b| b.name().to_string()));
        cands.extend(crate::concept_names());
        let mut best: Option<(usize, String)> = None;
        for c in cands {
            let d = levenshtein(name, &c);
            if d <= 2 && d < name.len() && best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                best = Some((d, c));
            }
        }
        best.map(|b| b.1)
    }

    fn unknown_name(&self, code: &'static str, what: &str, name: &str, span: Span) -> Diag {
        let mut d = Diag::new(code, format!("unknown {} `{}`", what, name), span);
        let literal = match name {
            "True" => Some("true"),
            "False" => Some("false"),
            _ => None,
        };
        if let Some(l) = literal {
            return d.hint(keyword_hint(name).unwrap_or("")).fix(span, l, format!("write `{}`", l));
        }
        if let Some(h) = keyword_hint(name) {
            d = d.hint(h);
        } else if self.top_names.contains(name) && !self.stack.last().unwrap().is_main {
            d = d.hint(format!("`{}` is a top-level variable that is reassigned, so functions cannot read it; pass it as an argument", name));
        } else if let Some(s) = self.suggest_name(name) {
            d = d.hint(format!("did you mean `{}`?", s)).repair(match crate::builtins::Builtin::from_name(&s) {
                Some(b) => format!("write `{}{}`", s, b.signature()),
                None => format!("write `{}`", crate::concept_signature(&s).unwrap_or_else(|| s.clone())),
            });
            // only near-certain typos become automatic fixes (`foo`->`bool` must not be applied)
            let dist = levenshtein(name, &s);
            if dist == 1 || (dist == 2 && name.chars().count() >= 6) {
                d = d.fix(span, s.clone(), format!("replace with `{}`", s));
            }
        }
        if d.repair.is_none() && code == "E0402" {
            d = d.repair(format!("a name made inside a loop, block or lambda is not visible outside it: assign it first (`{}=0`, `{}=[]`, `{}=\"\"`) or fix the spelling", name, name, name));
        }
        d
    }

    // ------------------------------------------------------- instantiation
    fn instantiate(&mut self, fidx: usize, args: &[Type], span: Span) -> R<(InstId, Type)> {
        let f = self.funcs[fidx];
        if args.len() != f.params.len() {
            return Err(Diag::new("E0303", format!("`{}` takes {} argument(s), got {}", f.name, f.params.len(), args.len()), span)
                .hint(format!("signature: {}({})", f.name, f.params.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(",")))
                .repair(format!("call it as {}({})", f.name, f.params.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(","))));
        }
        self.instantiated.insert(fidx);
        let resolved: Vec<Type> = args.iter().map(|t| self.sub.resolve(t)).collect();
        let concrete = resolved.iter().all(|t| t.is_concrete());
        if concrete {
            if let Some(&id) = self.memo.get(&(fidx, resolved.clone())) {
                return Ok((id, self.insts[id as usize].ret.clone()));
            }
        } else {
            for c in self.stack.iter().rev() {
                if self.insts[c.inst as usize].kind == InstKind::Func(fidx) {
                    let id = c.inst;
                    let ps: Vec<Type> = self.insts[id as usize].params.iter().map(|&p| self.insts[id as usize].vars[p as usize].ty.clone()).collect();
                    for (i, (p, a)) in ps.iter().zip(args).enumerate() {
                        if self.sub.unify(p, a).is_err() {
                            return Err(Diag::new("E0305", format!("recursive call to `{}`: argument {} has type {} but the parameter is {}", f.name, i + 1, self.show(a), self.show(p)), span));
                        }
                    }
                    return Ok((id, self.insts[id as usize].ret.clone()));
                }
            }
        }
        if self.stack.len() > 200 {
            return Err(Diag::new("E0310", format!("instantiation of `{}` recurses with ever-changing types (polymorphic recursion is not supported)", f.name), span)
                .hint("add type annotations to the parameters"));
        }
        let dry = self.stack.last().map(|c| c.dry).unwrap_or(false);
        let id = self.insts.len() as InstId;
        self.insts.push(Instance {
            kind: InstKind::Func(fidx),
            name: f.name.clone(),
            params: vec![],
            captures: vec![],
            falls_off: false,
            filter_as_map: HashSet::new(),
            ret: Type::Unit,
            vars: vec![],
            types: HashMap::new(),
            names: HashMap::new(),
            calls: HashMap::new(),
            ufcs: HashSet::new(),
            assigns: HashMap::new(),
            lambdas: HashMap::new(),
            loops: HashMap::new(),
            canonical: id,
            dry,
        });
        let ret = match &f.ret {
            Some(t) => self.type_of_ast(t)?,
            None => self.sub.fresh(),
        };
        self.insts[id as usize].ret = ret.clone();
        if concrete {
            self.memo.insert((fidx, resolved), id);
        }
        self.stack.push(Ctx { inst: id, scopes: vec![HashMap::new()], loop_depth: 0, ret: ret.clone(), is_main: false, parent: None, dry });
        for (i, p) in f.params.iter().enumerate() {
            let pt = match &p.ty {
                Some(t) => self.type_of_ast(t)?,
                None => self.sub.fresh(),
            };
            if self.sub.unify(&pt, &args[i]).is_err() {
                let (pa, aa) = (self.show(&pt), self.show(&args[i]));
                self.stack.pop();
                let mut d = Diag::new("E0304", format!("argument {} of `{}` must be {}, found {}", i + 1, f.name, pa, aa), span);
                if (pa == "float" && aa == "int") || (pa == "int" && aa == "float") {
                    d = d.hint(format!("convert explicitly: {}(x)", pa));
                }
                return Err(d);
            }
            if self.insts[id as usize].params.iter().any(|&q| self.insts[id as usize].vars[q as usize].name == p.name) {
                self.stack.pop();
                return Err(Diag::new("E0406", format!("duplicate parameter `{}`", p.name), p.span));
            }
            let v = self.declare(&p.name, pt);
            self.insts[id as usize].params.push(v);
        }
        let bt = self.expr(&f.body);
        let bt = match bt {
            Ok(t) => t,
            Err(e) => {
                self.stack.pop();
                return Err(e);
            }
        };
        // `f(xs)=@x:xs{c?^x}`: the value comes only from `^`; falling off the end is a runtime error
        let ends_without_value = self.sub.shallow(&bt) == Type::Unit;
        if self.sub.unify(&bt, &ret).is_err() && ends_without_value {
            self.insts[id as usize].falls_off = true;
        } else if self.sub.unify(&bt, &ret).is_err() {
            let d = Diag::new("E0306", format!("`{}` returns {} here, but {} elsewhere", f.name, self.show(&bt), self.show(&ret)), f.body.span)
                .hint("all `^` returns and the final expression must have the same type");
            self.stack.pop();
            return Err(d);
        }
        self.stack.pop();
        Ok((id, ret))
    }

    fn new_lambda(&mut self, expr: ExprId, params: &[(String, Option<&TypeAst>)], body: &Expr, expected: Option<&[Type]>) -> R<(InstId, Type)> {
        let parent_inst = self.stack.last().unwrap().inst;
        let dry = self.stack.last().unwrap().dry;
        let id = self.insts.len() as InstId;
        let pname = self.insts[parent_inst as usize].name.clone();
        self.insts.push(Instance {
            kind: InstKind::Lambda { expr, parent: parent_inst },
            name: format!("{}.lambda{}", pname, expr),
            params: vec![],
            captures: vec![],
            falls_off: false,
            filter_as_map: HashSet::new(),
            ret: Type::Unit,
            vars: vec![],
            types: HashMap::new(),
            names: HashMap::new(),
            calls: HashMap::new(),
            ufcs: HashSet::new(),
            assigns: HashMap::new(),
            lambdas: HashMap::new(),
            loops: HashMap::new(),
            canonical: id,
            dry,
        });
        let ret = self.sub.fresh();
        self.insts[id as usize].ret = ret.clone();
        let parent_ctx = self.stack.len() - 1;
        self.stack.push(Ctx { inst: id, scopes: vec![HashMap::new(), HashMap::new()], loop_depth: 0, ret: ret.clone(), is_main: false, parent: Some(parent_ctx), dry });
        let mut ptys = Vec::new();
        for (i, (name, ann)) in params.iter().enumerate() {
            let mut pt = match ann {
                Some(t) => match self.type_of_ast(t) {
                    Ok(t) => t,
                    Err(e) => {
                        self.stack.pop();
                        return Err(e);
                    }
                },
                None => self.sub.fresh(),
            };
            if let Some(ex) = expected {
                if self.sub.unify(&pt, &ex[i]).is_err() {
                    let d = Diag::new("E0304", format!("lambda parameter `{}` is {}, but {} is expected here", name, self.show(&pt), self.show(&ex[i])), body.span);
                    self.stack.pop();
                    return Err(d);
                }
                pt = ex[i].clone();
            }
            let v = self.new_var(name, pt.clone());
            self.ctx().scopes[1].insert(name.clone(), v);
            self.insts[id as usize].params.push(v);
            ptys.push(pt);
        }
        let bt = match self.expr(body) {
            Ok(t) => t,
            Err(e) => {
                self.stack.pop();
                return Err(e);
            }
        };
        if self.sub.unify(&bt, &ret).is_err() {
            let d = Diag::new("E0306", format!("lambda returns {} here, but {} elsewhere", self.show(&bt), self.show(&ret)), body.span);
            self.stack.pop();
            return Err(d);
        }
        self.stack.pop();
        self.cur().lambdas.insert(expr, id);
        Ok((id, Type::Func(ptys, Box::new(ret))))
    }

    /// Check an argument that must be a function with the given parameter types.
    fn fn_arg(&mut self, e: &Expr, params: Vec<Type>) -> R<Type> {
        if let ExprKind::Lambda(ps, body) = &e.kind {
            if ps.len() == params.len() {
                let pv: Vec<(String, Option<&TypeAst>)> = ps.iter().map(|p| (p.name.clone(), p.ty.as_ref())).collect();
                let (_, t) = self.new_lambda(e.id, &pv, body, Some(&params))?;
                self.record(e, &t);
                return Ok(t);
            }
        }
        let t = self.expr(e)?;
        let ret = self.sub.fresh();
        let want = Type::Func(params.clone(), Box::new(ret));
        self.unify_or(&t, &want, |s| {
            Diag::new("E0307", format!("expected a function taking {} argument(s) ({}), found {}", params.len(), params.iter().map(|p| s.show(p)).collect::<Vec<_>>().join(","), s.show(&t)), e.span)
                .hint("pass a lambda, e.g. `\\x.x*2`")
        })?;
        Ok(t)
    }

    // ------------------------------------------------------- constraints
    fn try_cons(&mut self, c: &Cons) -> R<bool> {
        let sn = self.snames();
        let sh = |s: &Self, t: &Type| s.sub.shallow(t);
        Ok(match c {
            Cons::Arith(t, sp) => match sh(self, t) {
                Type::Int | Type::Float | Type::Never => true,
                Type::Var(_) => self.sub.is_numlit(t),
                o => return Err(Diag::new("E0308", format!("expected a number (int or float), found {}", o.display(&sn)), *sp)),
            },
            Cons::Add(t, sp) => match sh(self, t) {
                Type::Int | Type::Float | Type::Str | Type::Array(_) | Type::Never => true,
                Type::Var(_) => self.sub.is_numlit(t),
                o => return Err(Diag::new("E0308", format!("`+` is not defined for {}", o.display(&sn)), *sp).hint("`+` works on numbers, strings and arrays")),
            },
            Cons::Ord(t, sp) => match sh(self, t) {
                Type::Int | Type::Float | Type::Str | Type::Never | Type::Bool => true,
                Type::Array(e) => {
                    self.push_cons(Cons::Ord(*e, *sp));
                    true
                }
                Type::Tuple(ts) => {
                    for t in ts {
                        self.push_cons(Cons::Ord(t, *sp));
                    }
                    true
                }
                Type::Var(_) => self.sub.is_numlit(t),
                o => return Err(Diag::new("E0308", format!("values of type {} cannot be ordered", o.display(&sn)), *sp).hint("ordering (`<`, sort, min, max) works on int, float and str")),
            },
            Cons::Len(t, sp) => match sh(self, t) {
                Type::Array(_) | Type::Str | Type::Map(..) | Type::Range | Type::Any => true,
                Type::Var(_) => false,
                o => return Err(Diag::new("E0308", format!("`len` is not defined for {}", o.display(&sn)), *sp)),
            },
            Cons::Joinable(t, sp) => match sh(self, t) {
                Type::Array(_) | Type::Str | Type::Map(..) | Type::Range | Type::Any | Type::Tuple(_) => true,
                Type::Var(_) => false,
                o => return Err(Diag::new("E0311", format!("cannot join the items of {}", o.display(&sn)), *sp).hint("join an array: join(xs,\" \")")),
            },
            Cons::SeqLike(t, sp) => match sh(self, t) {
                Type::Array(_) | Type::Str => true,
                Type::Var(_) => false,
                o => return Err(Diag::new("E0308", format!("expected an array or a string, found {}", o.display(&sn)), *sp)),
            },
            Cons::Truthy(t, sp) => match sh(self, t) {
                Type::Bool | Type::Int | Type::Float | Type::Str | Type::Array(_) | Type::Map(..) | Type::Any | Type::Never => true,
                Type::Var(_) => self.sub.is_numlit(t),
                o => {
                    return Err(Diag::new("E0302", format!("condition must be bool, found {}", o.display(&sn)), *sp)
                        .hint("conditions accept bool, numbers (0 is false) and str/array/map (empty is false)"))
                }
            },
            Cons::MapKey(t, sp) => match sh(self, t) {
                Type::Int | Type::Str | Type::Bool => true,
                Type::Var(_) => self.sub.is_numlit(t),
                o => return Err(Diag::new("E0309", format!("map keys must be int, str or bool, found {}", o.display(&sn)), *sp)),
            },
            Cons::Conv { to, src, span } => {
                let st = sh(self, src);
                let ok = match (*to, &st) {
                    (_, Type::Var(_)) => {
                        if self.sub.is_numlit(src) {
                            true
                        } else {
                            return Ok(false);
                        }
                    }
                    ("int", Type::Int | Type::Float | Type::Str | Type::Bool | Type::Any) => true,
                    ("float", Type::Int | Type::Float | Type::Str | Type::Any) => true,
                    ("bool", Type::Bool | Type::Int | Type::Str | Type::Any) => true,
                    _ => false,
                };
                if !ok {
                    return Err(Diag::new("E0308", format!("cannot convert {} to {}", st.display(&sn), to), *span));
                }
                true
            }
            Cons::Iter { coll, elem, span } => {
                let e = match sh(self, coll) {
                    Type::Array(e) => *e,
                    Type::Range => Type::Int,
                    Type::Str => Type::Str,
                    Type::Map(k, _) => *k,
                    Type::Any => Type::Any,
                    Type::Var(_) => return Ok(false),
                    o => {
                        return Err(Diag::new("E0311", format!("cannot iterate over {}", o.display(&sn)), *span)
                            .hint("iterate over an array, a range `a..b`, a string or a map"))
                    }
                };
                let el = elem.clone();
                self.unify_or(&el, &e, |s| Diag::new("E0304", format!("element type mismatch: {} vs {}", s.show(&el), s.show(&e)), *span))?;
                true
            }
            Cons::Contains { coll, item, span } => {
                let want = match sh(self, coll) {
                    Type::Array(e) => *e,
                    Type::Str => Type::Str,
                    Type::Map(k, _) => *k,
                    Type::Var(_) => return Ok(false),
                    o => return Err(Diag::new("E0308", format!("cannot search in {}", o.display(&sn)), *span)),
                };
                let it = item.clone();
                self.unify_or(&it, &want, |s| Diag::new("E0304", format!("cannot search for {} in a collection of {}", s.show(&it), s.show(&want)), *span))?;
                true
            }
            Cons::Index { coll, idx, out, span, lit } => {
                let ct = sh(self, coll);
                let it = sh(self, idx);
                let idx_is_int = matches!(it, Type::Int) || self.sub.is_numlit(idx);
                let res = match ct {
                    Type::Array(e) => match it {
                        Type::Range => coll.clone(),
                        _ if idx_is_int => {
                            let _ = self.sub.unify(idx, &Type::Int);
                            *e
                        }
                        Type::Var(_) => return Ok(false),
                        o => return Err(Diag::new("E0312", format!("array index must be int or a range, found {}", o.display(&sn)), *span)),
                    },
                    Type::Str => match it {
                        Type::Range => Type::Str,
                        _ if idx_is_int => {
                            let _ = self.sub.unify(idx, &Type::Int);
                            Type::Str
                        }
                        Type::Var(_) => return Ok(false),
                        o => return Err(Diag::new("E0312", format!("string index must be int or a range, found {}", o.display(&sn)), *span)),
                    },
                    Type::Map(k, v) => {
                        let (ki, kk) = (idx.clone(), (*k).clone());
                        self.unify_or(&ki, &kk, |s| Diag::new("E0312", format!("map key must be {}, found {}", s.show(&kk), s.show(&ki)), *span))?;
                        *v
                    }
                    Type::Any => match it {
                        Type::Str | Type::Int | Type::Any => Type::Any,
                        _ if idx_is_int => {
                            let _ = self.sub.unify(idx, &Type::Int);
                            Type::Any
                        }
                        Type::Var(_) => return Ok(false),
                        o => return Err(Diag::new("E0312", format!("json values are indexed by str or int, found {}", o.display(&sn)), *span)),
                    },
                    Type::Range => {
                        let _ = self.sub.unify(idx, &Type::Int);
                        Type::Int
                    }
                    Type::Tuple(ts) => {
                        let _ = self.sub.unify(idx, &Type::Int);
                        match lit {
                            Some(k) if (*k as usize) < ts.len() => ts[*k as usize].clone(),
                            _ => {
                                return Err(Diag::new("E0312", format!("a record {} is indexed by a constant 0..{}", Type::Tuple(ts.clone()).display(&sn), ts.len() - 1), *span)
                                    .hint("records are arrays of different types; use `r[0]`, `r[1]`, or `a,b=r`"))
                            }
                        }
                    }
                    Type::Var(_) => return Ok(false),
                    o => return Err(Diag::new("E0312", format!("cannot index into {}", o.display(&sn)), *span)),
                };
                let o2 = out.clone();
                self.unify_or(&o2, &res, |s| Diag::new("E0304", format!("indexing yields {}, but {} is expected", s.show(&res), s.show(&o2)), *span))?;
                true
            }
            Cons::Field { base, name, out, span } => {
                let bt = sh(self, base);
                let ft = match bt {
                    Type::Struct(sid) => {
                        let si = &self.structs[sid as usize];
                        match si.fields.iter().find(|f| &f.0 == name) {
                            Some(f) => f.1.clone(),
                            None => {
                                return Err(Diag::new("E0313", format!("struct `{}` has no field `{}`", si.name, name), *span)
                                    .hint(format!("fields: {}", si.fields.iter().map(|f| f.0.clone()).collect::<Vec<_>>().join(", "))))
                            }
                        }
                    }
                    Type::Any => Type::Any,
                    Type::Var(_) => {
                        let owners: Vec<u32> = self.structs.iter().enumerate().filter(|(_, s)| s.fields.iter().any(|f| &f.0 == name)).map(|(i, _)| i as u32).collect();
                        if owners.len() == 1 {
                            let _ = self.sub.unify(base, &Type::Struct(owners[0]));
                            return self.try_cons(c);
                        }
                        return Ok(false);
                    }
                    o => {
                        return Err(Diag::new("E0313", format!("{} has no field `{}`", o.display(&sn), name), *span)
                            .hint("Deem has no methods on built-in types; call functions instead, e.g. `len(xs)` or `xs|len`"))
                    }
                };
                let o2 = out.clone();
                self.unify_or(&o2, &ft, |s| Diag::new("E0304", format!("field `{}` is {}, but {} is expected", name, s.show(&ft), s.show(&o2)), *span))?;
                true
            }
        })
    }

    fn solve(&mut self, final_pass: bool) -> R<()> {
        loop {
            let mut progress = false;
            let pending = std::mem::take(&mut self.cons);
            for (c, dry) in pending {
                match self.try_cons(&c) {
                    Ok(true) => progress = true,
                    Ok(false) => self.cons.push((c, dry)),
                    Err(e) => {
                        if dry {
                            continue;
                        }
                        return Err(e);
                    }
                }
            }
            if !progress {
                if final_pass && (self.sub.default_numlits() || self.default_truthy()) {
                    continue;
                }
                break;
            }
        }
        if final_pass {
            if let Some((c, _)) = self.cons.iter().find(|(_, dry)| !dry) {
                let sp = match c {
                    Cons::Arith(_, s) | Cons::Add(_, s) | Cons::Ord(_, s) | Cons::Len(_, s) | Cons::Joinable(_, s) | Cons::MapKey(_, s) | Cons::SeqLike(_, s) | Cons::Truthy(_, s) => *s,
                    Cons::Index { span, .. } | Cons::Field { span, .. } | Cons::Iter { span, .. } | Cons::Conv { span, .. } | Cons::Contains { span, .. } => *span,
                };
                return Err(Diag::new("E0320", "cannot infer the type of this expression", sp).hint("add a type annotation, e.g. `xs:[int]=[]` or `f(x:str)=...`"));
            }
        }
        Ok(())
    }

    /// A condition whose type is still unknown after inference is a plain bool.
    fn default_truthy(&mut self) -> bool {
        let mut changed = false;
        for (c, _) in self.cons.clone() {
            if let Cons::Truthy(t, _) = c {
                if matches!(self.sub.shallow(&t), Type::Var(_)) && !self.sub.is_numlit(&t) && self.sub.unify(&t, &Type::Bool).is_ok() {
                    changed = true;
                }
            }
        }
        changed
    }

    /// Check a value used as a condition (`c?..`, `@c{..}`, `!c`, `&&`, `||`).
    fn truthy(&mut self, t: &Type, span: Span) -> R<()> {
        let c = Cons::Truthy(t.clone(), span);
        if !self.try_cons(&c)? {
            self.push_cons(c);
        }
        Ok(())
    }

    // ------------------------------------------------------- expressions
    fn binop(&mut self, op: BinOp, l: Type, r: Type, span: Span) -> R<Type> {
        self.binop_at(op, l, r, span, None)
    }

    fn binop_at(&mut self, op: BinOp, l: Type, r: Type, span: Span, operands: Option<(Span, Span)>) -> R<Type> {
        if matches!(op, BinOp::And | BinOp::Or) {
            for t in [&l, &r] {
                self.truthy(t, span)?;
            }
            return Ok(Type::Bool);
        }
        // int with float is float (`sum(xs)/n`, `x*0.5`): the int side is converted
        let (sl, sr) = (self.sub.shallow(&l), self.sub.shallow(&r));
        if matches!((&sl, &sr), (Type::Int, Type::Float) | (Type::Float, Type::Int)) {
            return Ok(if op.is_cmp() { Type::Bool } else { Type::Float });
        }
        if self.sub.unify(&l, &r).is_err() {
            let (ls, rs) = (self.show(&l), self.show(&r));
            let mut d = Diag::new("E0302", format!("operator `{}` cannot combine {} and {}", op.text(), ls, rs), span);
            if (ls == "int" && rs == "float") || (ls == "float" && rs == "int") {
                d = d.hint("convert the int side with float(x) (or the float side with int(x))");
                if let Some((la, ra)) = operands {
                    let int_side = if ls == "int" { la } else { ra };
                    d = d.fix(int_side, "float($0)", "wrap the int operand in float(..)");
                }
            } else if ls == "str" || rs == "str" {
                d = d.hint("build strings with interpolation: \"{x}\" or str(x)").repair("write \"{a}{b}\" or str(n)+s instead of n+s");
            }
            return Err(d);
        }
        let res = if self.sub.shallow(&l) == Type::Never { r.clone() } else { l.clone() };
        match op {
            BinOp::Add => self.push_cons(Cons::Add(res.clone(), span)),
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => self.push_cons(Cons::Arith(res.clone(), span)),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => self.push_cons(Cons::Ord(res.clone(), span)),
            _ => {}
        }
        Ok(if op.is_cmp() { Type::Bool } else { res })
    }

    fn join(&mut self, a: Type, b: Type, span: Span, what: &str) -> R<Type> {
        let (sa, sb) = (self.sub.shallow(&a), self.sub.shallow(&b));
        if sa == Type::Never {
            return Ok(b);
        }
        if sb == Type::Never {
            return Ok(a);
        }
        self.unify_or(&a, &b, |s| Diag::new("E0314", format!("{} have different types: {} and {}", what, s.show(&a), s.show(&b)), span)
            .repair("give both branches one type, e.g. `c?[x]:[]` (not `c?[x]:\"\"`); for side effects only, use `if(c){..}else{..}`"))?;
        Ok(a)
    }

    pub fn expr(&mut self, e: &Expr) -> R<Type> {
        let t = self.expr_inner(e)?;
        self.record(e, &t);
        Ok(t)
    }

    fn expr_inner(&mut self, e: &Expr) -> R<Type> {
        use ExprKind::*;
        Ok(match &e.kind {
            Int(_) => self.sub.fresh_num(),
            Float(_) => Type::Float,
            Bool(_) => Type::Bool,
            Str(segs) => {
                for s in segs {
                    if let StrSeg::Expr(x) = s {
                        self.expr(x)?;
                    }
                }
                Type::Str
            }
            Name(n) => self.name(e, n)?,
            TypedHole(n) => {
                let t = self.sub.fresh();
                // snapshot of visible locals (without creating captures)
                let mut locals = Vec::new();
                let mut ci = Some(self.stack.len() - 1);
                while let Some(c) = ci {
                    let inst = self.stack[c].inst as usize;
                    for sc in self.stack[c].scopes.iter().rev() {
                        for (name, &v) in sc {
                            if !locals.iter().any(|(n, _): &(String, Type)| n == name) && name != "_" {
                                locals.push((name.clone(), self.insts[inst].vars[v as usize].ty.clone()));
                            }
                        }
                    }
                    ci = self.stack[c].parent;
                }
                for g in &self.globals {
                    locals.push((g.name.clone(), g.ty.clone()));
                }
                if !self.holes.iter().any(|h| h.0 == e.span) {
                    self.holes.push((e.span, n.clone(), t.clone(), locals));
                }
                t
            }
            Hole => match self.lookup_local("_") {
                Some(v) => {
                    self.cur().names.insert(e.id, NameRes::Local(v));
                    self.cur().vars[v as usize].ty.clone()
                }
                None => return Err(Diag::new("E0403", "`_` can only be used inside `|:` (map) or `|?` (filter)", e.span).hint("example: xs|:_*2")),
            },
            Array(xs) => {
                let el = self.sub.fresh();
                let mut ts = Vec::new();
                let mut mixed = false;
                for x in xs {
                    let t = self.expr(x)?;
                    if !mixed && self.sub.unify(&el, &t).is_err() {
                        mixed = true;
                    }
                    ts.push(t);
                }
                // elements of different types: a fixed-size record (`[name, 3, 1.5]`)
                if mixed {
                    Type::Tuple(ts)
                } else {
                    Type::arr(el)
                }
            }
            Map(kv) => {
                let (kt, vt) = (self.sub.fresh(), self.sub.fresh());
                for (k, v) in kv {
                    let a = self.expr(k)?;
                    self.unify_or(&kt, &a, |s| Diag::new("E0314", format!("map keys have different types: {} and {}", s.show(&kt), s.show(&a)), k.span))?;
                    let b = self.expr(v)?;
                    self.unify_or(&vt, &b, |s| Diag::new("E0314", format!("map values have different types: {} and {}", s.show(&vt), s.show(&b)), v.span))?;
                }
                self.push_cons(Cons::MapKey(kt.clone(), e.span));
                Type::Map(Box::new(kt), Box::new(vt))
            }
            Unary(op, x) => {
                let t = self.expr(x)?;
                match op {
                    UnOp::Neg => {
                        self.push_cons(Cons::Arith(t.clone(), e.span));
                        t
                    }
                    UnOp::Not => {
                        self.truthy(&t, e.span)?;
                        Type::Bool
                    }
                }
            }
            Binary(op, a, b) => {
                let l = self.expr(a)?;
                let r = self.expr(b)?;
                self.binop_at(*op, l, r, e.span, Some((a.span, b.span)))?
            }
            Range(a, b) => {
                for x in [a, b] {
                    let t = self.expr(x)?;
                    // a fractional bound (`2..sqrt(n)`) means its whole part
                    if self.sub.shallow(&t) != Type::Float {
                        self.unify_or(&t, &Type::Int, |s| Diag::new("E0302", format!("range bounds must be int, found {}", s.show(&t)), x.span))?;
                    }
                }
                Type::Range
            }
            Cond(c, a, b) => {
                let ct = self.expr(c)?;
                self.truthy(&ct, c.span)?;
                let at = self.expr(a)?;
                match b {
                    Some(b) => {
                        let bt = self.expr(b)?;
                        // `c?"text":n` — one branch is text, the other a number/bool: the result is text
                        let scalar = |s: &Self, t: &Type| matches!(s.sub.shallow(t), Type::Int | Type::Float | Type::Bool) || s.sub.is_numlit(t);
                        let is_str = |s: &Self, t: &Type| s.sub.shallow(t) == Type::Str;
                        // `r?r[0]:"none"` — an array against text: the array is shown as its items separated by spaces
                        let row = |s: &Self, t: &Type| matches!(s.sub.shallow(t), Type::Array(_) | Type::Tuple(_));
                        let scalar = |s: &Self, t: &Type| scalar(s, t) || row(s, t);
                        if (is_str(self, &at) && scalar(self, &bt)) || (scalar(self, &at) && is_str(self, &bt)) {
                            Type::Str
                        } else {
                            self.join(at, bt, e.span, "the two branches of `?:`")?
                        }
                    }
                    None => Type::Unit,
                }
            }
            Fallback(a, b) => {
                let at = self.expr(a)?;
                let bt = self.expr(b)?;
                self.join(at, bt, e.span, "both sides of `??`")?
            }
            Call { callee, args, .. } => self.call(e, callee, args)?,
            Index(a, i) => {
                let at = self.expr(a)?;
                let it = self.expr(i)?;
                let out = self.sub.fresh();
                let lit = match &i.kind {
                    ExprKind::Int(k) => Some(*k),
                    _ => None,
                };
                let c = Cons::Index { coll: at, idx: it, out: out.clone(), span: e.span, lit };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                out
            }
            Field(a, f) => {
                let at = self.expr(a)?;
                let out = self.sub.fresh();
                let c = Cons::Field { base: at, name: f.clone(), out: out.clone(), span: e.span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                out
            }
            Lambda(ps, body) => {
                let pv: Vec<(String, Option<&TypeAst>)> = ps.iter().map(|p| (p.name.clone(), p.ty.as_ref())).collect();
                self.new_lambda(e.id, &pv, body, None)?.1
            }
            MapPipe(xs, body) | FilterPipe(xs, body) => {
                let ct = self.expr(xs)?;
                let el = self.sub.fresh();
                let c = Cons::Iter { coll: ct, elem: el.clone(), span: xs.span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                let pname = self.elem_name(body);
                let (lid, ft) = self.new_lambda(e.id, &[(pname, None)], body, Some(&[el.clone()]))?;
                let _ = lid;
                let Type::Func(_, ret) = ft else { unreachable!() };
                // `s|?isalpha(_)?f(_):_` — a "filter" whose body picks a value is a map
                let value_cond = matches!(&body.kind, Cond(_, _, Some(_))) && !matches!(self.sub.shallow(&ret), Type::Bool | Type::Var(_));
                if matches!(e.kind, FilterPipe(..)) && value_cond {
                    self.cur().filter_as_map.insert(e.id);
                    Type::arr(*ret)
                } else if matches!(e.kind, FilterPipe(..)) {
                    let r = *ret;
                    self.unify_or(&r, &Type::Bool, |s| Diag::new("E0302", format!("filter condition must be bool, found {}", s.show(&r)), body.span))?;
                    Type::arr(el)
                } else {
                    Type::arr(*ret)
                }
            }
            Block(stmts) => {
                self.ctx().scopes.push(HashMap::new());
                let mut t = Type::Unit;
                for (i, s) in stmts.iter().enumerate() {
                    let r = self.stmt(s);
                    match r {
                        Ok(st) => {
                            if i + 1 == stmts.len() {
                                t = st
                            } else if self.sub.shallow(&st) == Type::Never {
                                t = Type::Never
                            }
                        }
                        Err(d) => {
                            self.ctx().scopes.pop();
                            return Err(d);
                        }
                    }
                }
                self.ctx().scopes.pop();
                if t != Type::Never && stmts.len() > 1 {
                    // a block that contains an unconditional return before the end still yields the last stmt type
                }
                t
            }
            While(c, body) => {
                if let Some(c) = c {
                    let ct = self.expr(c)?;
                    self.truthy(&ct, c.span)?;
                }
                self.ctx().loop_depth += 1;
                let r = self.expr(body);
                self.ctx().loop_depth -= 1;
                r?;
                Type::Unit
            }
            For { idx, var, iter, body } => {
                let ct = self.expr(iter)?;
                let el = self.sub.fresh();
                let c = Cons::Iter { coll: ct, elem: el.clone(), span: iter.span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                self.ctx().scopes.push(HashMap::new());
                let iv = idx.as_ref().map(|i| self.declare(i, Type::Int));
                let vv = self.declare(var, el);
                self.cur().loops.insert(e.id, (iv, vv));
                self.ctx().loop_depth += 1;
                let r = self.expr(body);
                self.ctx().loop_depth -= 1;
                self.ctx().scopes.pop();
                r?;
                Type::Unit
            }
            Break | Continue => {
                if self.ctx().loop_depth == 0 {
                    return Err(Diag::new("E0415", format!("`{}` outside of a loop", if matches!(e.kind, Break) { "@^" } else { "@>" }), e.span));
                }
                Type::Never
            }
            Return(v) => {
                if self.ctx().is_main && v.is_some() {
                    return Err(Diag::new("E0416", "`^value` is only allowed inside functions", e.span).hint("at the top level a bare `^` ends the program; print the value first"));
                }
                let t = match v {
                    Some(v) => self.expr(v)?,
                    None => Type::Unit,
                };
                let rt = self.ctx().ret.clone();
                self.unify_or(&t, &rt, |s| Diag::new("E0306", format!("returning {} but the function returns {}", s.show(&t), s.show(&rt)), e.span))?;
                Type::Never
            }
        })
    }

    fn name(&mut self, e: &Expr, n: &str) -> R<Type> {
        if let Some(v) = self.lookup_local(n) {
            self.cur().names.insert(e.id, NameRes::Local(v));
            return Ok(self.cur().vars[v as usize].ty.clone());
        }
        if let Some(&g) = self.global_by_name.get(n) {
            self.cur().names.insert(e.id, NameRes::Global(g));
            return Ok(self.globals[g as usize].ty.clone());
        }
        if let Some(&fi) = self.func_by_name.get(n) {
            let nparams = self.funcs[fi].params.len();
            let ps: Vec<Type> = (0..nparams).map(|_| self.sub.fresh()).collect();
            let (id, ret) = self.instantiate(fi, &ps, e.span)?;
            self.cur().names.insert(e.id, NameRes::FuncValue(id));
            return Ok(Type::Func(ps, Box::new(ret)));
        }
        if n == "pi" {
            self.cur().names.insert(e.id, NameRes::Pi);
            return Ok(Type::Float);
        }
        if Builtin::from_name(n).is_some() {
            return Err(Diag::new("E0417", format!("built-in `{}` cannot be used as a value", n), e.span).fix_join_next(e.span, "remove the space before `(`").repair(format!("call `{}(x)` or pass `\\x.{}(x)`", n, n)).hint(format!("to call it write `{}(..)` with no space before `(`; to pass it as a value wrap it: `\\x.{}(x)`", n, n)));
        }
        if self.struct_by_name.contains_key(n) {
            return Err(Diag::new("E0417", format!("struct `{}` is not a value", n), e.span).hint(format!("construct it with `{}(...)`", n)));
        }
        Err(self.unknown_name("E0402", "variable", n, e.span))
    }

    fn call(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> R<Type> {
        let named: Option<(String, Vec<&Expr>, bool)> = match &callee.kind {
            ExprKind::Name(n) => {
                // A variable may share a builtin's name (`sum=0`, `max=xs[0]`): a call goes to
                // the variable only if it is known to hold a function, otherwise to the builtin.
                let var_ty = match self.lookup_local(n) {
                    Some(v) => Some(self.cur().vars[v as usize].ty.clone()),
                    None => self.global_by_name.get(n).map(|&g| self.globals[g as usize].ty.clone()),
                };
                let is_value = match var_ty {
                    None => false,
                    Some(t) => Builtin::from_name(n).is_none() || matches!(self.sub.shallow(&t), Type::Func(..)),
                };
                if is_value {
                    None
                } else {
                    Some((n.clone(), args.iter().collect(), false))
                }
            }
            ExprKind::Field(base, m) => {
                let is_field = self.structs.iter().any(|s| s.fields.iter().any(|f| &f.0 == m));
                let is_fn = self.func_by_name.contains_key(m) || Builtin::from_name(m).is_some();
                if !is_field && is_fn {
                    let mut v: Vec<&Expr> = vec![&**base];
                    v.extend(args.iter());
                    Some((m.clone(), v, true))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((n, args, ufcs)) = named {
            if ufcs {
                self.cur().ufcs.insert(e.id);
            }
            if let Some(&fi) = self.func_by_name.get(&n) {
                let mut ts = Vec::new();
                for a in &args {
                    ts.push(self.expr(a)?);
                }
                let (id, ret) = self.instantiate(fi, &ts, e.span)?;
                self.cur().calls.insert(e.id, CallTarget::Inst(id));
                return Ok(ret);
            }
            if let Some(&si) = self.struct_by_name.get(&n) {
                let fields = self.structs[si as usize].fields.clone();
                if fields.len() != args.len() {
                    return Err(Diag::new("E0303", format!("`{}` has {} field(s), got {} argument(s)", n, fields.len(), args.len()), e.span)
                        .hint(format!("{}({})", n, fields.iter().map(|f| format!("{}:{}", f.0, f.1.display(&self.snames()))).collect::<Vec<_>>().join(","))));
                }
                for (a, (fname, ft)) in args.iter().zip(fields.iter()) {
                    let t = self.expr(a)?;
                    self.unify_or(&t, ft, |s| Diag::new("E0304", format!("field `{}` of `{}` must be {}, found {}", fname, n, s.show(ft), s.show(&t)), a.span))?;
                }
                self.cur().calls.insert(e.id, CallTarget::Ctor(si));
                return Ok(Type::Struct(si));
            }
            // `char(n)` is how models spell `chr(n)` (Benchmark C, Qwen-7B in every run)
            // `read()` / `readline()` with no arguments: a line of standard input, like `input()`
            let alias = match (n.as_str(), args.len()) {
                ("char", _) => Some(Builtin::Chr),
                ("read" | "readline" | "readln", 0) => Some(Builtin::Input),
                _ => None,
            };
            if let Some(b) = alias.or(Builtin::from_name(&n)) {
                let t = self.builtin(b, &args, e.span)?;
                self.cur().calls.insert(e.id, CallTarget::Builtin(b));
                return Ok(t);
            }
            return Err(self.unknown_name("E0401", "function", &n, callee.span));
        }
        // indirect call through a function value
        let ft = self.expr(callee)?;
        let mut ts = Vec::new();
        for a in args {
            ts.push(self.expr(a)?);
        }
        let ret = self.sub.fresh();
        let want = Type::Func(ts.clone(), Box::new(ret.clone()));
        self.unify_or(&ft, &want, |s| {
            Diag::new("E0307", format!("cannot call a value of type {} with arguments ({})", s.show(&ft), ts.iter().map(|t| s.show(t)).collect::<Vec<_>>().join(",")), e.span)
        })?;
        self.cur().calls.insert(e.id, CallTarget::Indirect);
        Ok(ret)
    }

    fn builtin(&mut self, b: Builtin, args: &[&Expr], span: Span) -> R<Type> {
        use Builtin as B;
        let n = args.len();
        let arity = |ok: bool| -> R<()> {
            if ok {
                Ok(())
            } else {
                let mut d = Diag::new("E0303", format!("`{}` called with {} argument(s)", b.name(), n), span).hint(format!("signature: {}{}", b.name(), b.signature()));
                d = if matches!(b, B::Min | B::Max) && n > 2 {
                    d.repair(format!("pass an array: {}([a,b,c])", b.name()))
                } else {
                    d.repair(format!("call it as {}{}", b.name(), b.signature()))
                };
                Err(d)
            }
        };
        let want = |s: &mut Self, e: &Expr, t: &Type, ty: Type| -> R<()> {
            if s.sub.unify(t, &ty).is_err() {
                let mut d = Diag::new("E0304", format!("`{}` expects {} here, found {}", b.name(), ty.display(&s.snames()), s.show(t)), e.span)
                    .hint(format!("signature: {}{}", b.name(), b.signature()));
                if b == B::Append {
                    d = d.hint("`append(path,text)` appends to a file; to add an element use `push(xs,v)` or `xs+=[v]`");
                }
                return Err(d);
            }
            Ok(())
        };
        // Higher-order builtins check their function argument with the element type as context.
        match b {
            B::Map | B::Filter | B::Any | B::All | B::Sortby => {
                arity(n == 2)?;
                let ct = self.expr(args[0])?;
                let el = self.sub.fresh();
                let c = Cons::Iter { coll: ct.clone(), elem: el.clone(), span: args[0].span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                let ft = self.fn_arg(args[1], vec![el.clone()])?;
                let Type::Func(_, ret) = self.sub.resolve(&ft) else { unreachable!() };
                return Ok(match b {
                    B::Map => Type::arr(*ret),
                    B::Filter | B::Any | B::All => {
                        want(self, args[1], &ret, Type::Bool)?;
                        if b == B::Filter {
                            Type::arr(el)
                        } else {
                            Type::Bool
                        }
                    }
                    _ => {
                        if self.sub.shallow(&ct) == Type::Any {
                            // sorting a JSON array: elements stay dynamic
                            self.push_cons(Cons::Ord(*ret, span));
                            return Ok(Type::Any);
                        }
                        want(self, args[0], &ct, Type::arr(el))?;
                        self.push_cons(Cons::Ord(*ret, span));
                        ct
                    }
                });
            }
            B::Fold => {
                arity(n == 3)?;
                let ct = self.expr(args[0])?;
                let el = self.sub.fresh();
                let c = Cons::Iter { coll: ct, elem: el.clone(), span: args[0].span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                let acc = self.expr(args[1])?;
                let ft = self.fn_arg(args[2], vec![acc.clone(), el])?;
                let Type::Func(_, ret) = self.sub.resolve(&ft) else { unreachable!() };
                want(self, args[2], &ret, acc.clone())?;
                return Ok(acc);
            }
            _ => {}
        }
        let mut ts = Vec::new();
        for a in args {
            ts.push(self.expr(a)?);
        }
        let t0 = ts.first().cloned().unwrap_or(Type::Unit);
        Ok(match b {
            B::Getor => return Err(Diag::new("E0303", "internal: deem__getor is inserted by the compiler", span)),
            B::Sget | B::Stake | B::Sset => {
                let k = match &args[0].kind {
                    ExprKind::Int(k) => *k,
                    _ => return Err(Diag::new("E0303", "internal: state cell id must be a literal", span)),
                };
                let t = match self.state_ty.get(&k) {
                    Some(t) => t.clone(),
                    None => {
                        let t = self.sub.fresh();
                        self.state_ty.insert(k, t.clone());
                        t
                    }
                };
                if b == B::Sset {
                    arity(n == 2)?;
                    want(self, args[1], &ts[1], t)?;
                    Type::Unit
                } else {
                    t
                }
            }
            B::Print | B::Show => Type::Unit,
            B::Str | B::Type | B::Tojson => {
                arity(n == 1)?;
                Type::Str
            }
            B::Int | B::Float | B::Bool => {
                arity(n == 1)?;
                let to = match b {
                    B::Int => "int",
                    B::Float => "float",
                    _ => "bool",
                };
                self.push_cons(Cons::Conv { to, src: t0, span });
                match b {
                    B::Int => Type::Int,
                    B::Float => Type::Float,
                    _ => Type::Bool,
                }
            }
            B::Len => {
                arity(n == 1)?;
                self.push_cons(Cons::Len(t0, span));
                Type::Int
            }
            B::Fail => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Never
            }
            B::Assert => {
                arity(n == 1 || n == 2)?;
                want(self, args[0], &t0, Type::Bool)?;
                if n == 2 {
                    want(self, args[1], &ts[1], Type::Str)?;
                }
                Type::Unit
            }
            B::Abs => {
                arity(n == 1)?;
                self.push_cons(Cons::Arith(t0.clone(), span));
                t0
            }
            B::Min | B::Max => {
                arity(n == 1 || n == 2)?;
                if n == 1 {
                    let el = self.sub.fresh();
                    let c = Cons::Iter { coll: t0, elem: el.clone(), span };
                    if !self.try_cons(&c)? {
                        self.push_cons(c);
                    }
                    self.push_cons(Cons::Ord(el.clone(), span));
                    el
                } else {
                    let t1 = ts[1].clone();
                    self.unify_or(&t0, &t1, |s| Diag::new("E0302", format!("`{}` arguments have different types: {} and {}", b.name(), s.show(&t0), s.show(&t1)), span))?;
                    self.push_cons(Cons::Ord(t0.clone(), span));
                    t0
                }
            }
            B::Sqrt | B::Sin | B::Cos | B::Tan | B::Exp | B::Log | B::Floor | B::Ceil | B::Round => {
                arity(n == 1)?;
                self.push_cons(Cons::Arith(t0, span));
                if matches!(b, B::Floor | B::Ceil | B::Round) {
                    Type::Int
                } else {
                    Type::Float
                }
            }
            B::Error => {
                arity(n == 0)?;
                Type::Str
            }
            B::Rand | B::Args | B::Input | B::Time => {
                arity(n == 0)?;
                match b {
                    B::Rand | B::Time => Type::Float,
                    B::Args => Type::arr(Type::Str),
                    _ => Type::Str,
                }
            }
            B::Randint => {
                arity(n == 2)?;
                want(self, args[0], &ts[0], Type::Int)?;
                want(self, args[1], &ts[1], Type::Int)?;
                Type::Int
            }
            B::Seed => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Int)?;
                Type::Unit
            }
            B::Sum | B::Prod => {
                arity(n == 1)?;
                let el = self.sub.fresh();
                let c = Cons::Iter { coll: t0, elem: el.clone(), span };
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                self.push_cons(Cons::Arith(el.clone(), span));
                el
            }
            B::Sort => {
                arity(n == 1)?;
                let el = self.sub.fresh();
                want(self, args[0], &t0, Type::arr(el.clone()))?;
                self.push_cons(Cons::Ord(el, span));
                t0
            }
            B::Rev => {
                arity(n == 1)?;
                self.push_cons(Cons::SeqLike(t0.clone(), span));
                t0
            }
            B::Push => {
                arity(n == 2)?;
                let el = self.sub.fresh();
                want(self, args[0], &t0, Type::arr(el.clone()))?;
                want(self, args[1], &ts[1], el)?;
                t0
            }
            B::Pop => {
                arity(n == 1)?;
                let el = self.sub.fresh();
                want(self, args[0], &t0, Type::arr(el))?;
                t0
            }
            B::Fill => {
                arity(n == 2)?;
                want(self, args[0], &t0, Type::Int)?;
                Type::arr(ts[1].clone())
            }
            B::Find | B::Has | B::Contains => {
                arity(n == 2)?;
                self.push_cons(Cons::Contains { coll: t0, item: ts[1].clone(), span });
                if b == B::Find {
                    Type::Int
                } else {
                    Type::Bool
                }
            }
            B::Keys | B::Vals => {
                arity(n == 1)?;
                if self.sub.shallow(&t0) == Type::Any {
                    return Ok(Type::arr(if b == B::Keys { Type::Str } else { Type::Any }));
                }
                let (k, v) = (self.sub.fresh(), self.sub.fresh());
                want(self, args[0], &t0, Type::Map(Box::new(k.clone()), Box::new(v.clone())))?;
                Type::arr(if b == B::Keys { k } else { v })
            }
            B::Del => {
                arity(n == 2)?;
                let (k, v) = (self.sub.fresh(), self.sub.fresh());
                want(self, args[0], &t0, Type::Map(Box::new(k.clone()), Box::new(v)))?;
                want(self, args[1], &ts[1], k)?;
                t0
            }
            B::Join => {
                arity(n == 2)?;
                let c = Cons::Joinable(t0, span);
                if !self.try_cons(&c)? {
                    self.push_cons(c);
                }
                want(self, args[1], &ts[1], Type::Str)?;
                Type::Str
            }
            B::Split => {
                arity(n == 1 || n == 2)?;
                want(self, args[0], &t0, Type::Str)?;
                if n == 2 {
                    want(self, args[1], &ts[1], Type::Str)?;
                }
                Type::arr(Type::Str)
            }
            B::Chars | B::Lines => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::arr(Type::Str)
            }
            B::Isalpha | B::Isdigit | B::Isspace | B::Isupper | B::Islower => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Bool
            }
            B::Trim | B::Upper | B::Lower | B::Read => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Str
            }
            B::Replace => {
                arity(n == 3)?;
                for i in 0..3 {
                    want(self, args[i], &ts[i], Type::Str)?;
                }
                Type::Str
            }
            B::Starts | B::Ends => {
                arity(n == 2)?;
                want(self, args[0], &t0, Type::Str)?;
                want(self, args[1], &ts[1], Type::Str)?;
                Type::Bool
            }
            B::Ord => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Int
            }
            B::Chr => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Int)?;
                Type::Str
            }
            B::Slice => {
                arity(n == 3)?;
                self.push_cons(Cons::SeqLike(t0.clone(), span));
                want(self, args[1], &ts[1], Type::Int)?;
                want(self, args[2], &ts[2], Type::Int)?;
                t0
            }
            B::Edit | B::Lcs => {
                arity(n == 2)?;
                // two texts or two arrays of the same kind
                self.unify_or(&t0, &ts[1], |s| Diag::new("E0304", format!("`{}` compares two sequences of one type, found {} and {}", b.name(), s.show(&t0), s.show(&ts[1])), span))?;
                self.push_cons(Cons::SeqLike(t0, span));
                Type::Int
            }
            B::Lis => {
                arity(n == 1)?;
                let el = self.sub.fresh();
                want(self, args[0], &t0, Type::arr(el.clone()))?;
                self.push_cons(Cons::Ord(el, span));
                Type::Int
            }
            B::Knap => {
                arity(n == 2)?;
                want(self, args[0], &t0, Type::Int)?;
                want(self, args[1], &ts[1], Type::arr(Type::arr(Type::Int)))?;
                Type::Int
            }
            B::Ways | B::Mincoins => {
                arity(n == 2)?;
                want(self, args[0], &t0, Type::Int)?;
                want(self, args[1], &ts[1], Type::arr(Type::Int))?;
                Type::Int
            }
            B::Dot => {
                arity(n == 2)?;
                let el = self.sub.fresh();
                want(self, args[0], &t0, Type::arr(el.clone()))?;
                want(self, args[1], &ts[1], Type::arr(el.clone()))?;
                self.push_cons(Cons::Arith(el.clone(), span));
                el
            }
            B::Matmul => {
                arity(n == 2)?;
                let m = Type::arr(Type::arr(Type::Float));
                want(self, args[0], &t0, m.clone())?;
                want(self, args[1], &ts[1], m.clone())?;
                m
            }
            B::Write | B::Append => {
                arity(n == 2)?;
                want(self, args[0], &t0, Type::Str)?;
                want(self, args[1], &ts[1], Type::Str)?;
                Type::Unit
            }
            B::Exists => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Bool
            }
            B::Json => {
                arity(n == 1)?;
                want(self, args[0], &t0, Type::Str)?;
                Type::Any
            }
            B::Map | B::Filter | B::Any | B::All | B::Sortby | B::Fold => unreachable!(),
        })
    }

    // -------------------------------------------------------- statements
    fn stmt(&mut self, s: &Stmt) -> R<Type> {
        match s {
            Stmt::Expr(e) => {
                let t = self.expr(e)?;
                if let ExprKind::Name(n) = &e.kind {
                    if matches!(self.cur().names.get(&e.id), Some(NameRes::FuncValue(_))) {
                        return Err(Diag::new("E0420", format!("this statement has no effect: `{}` is a function that is not called", n), e.span)
                            .hint(format!("call it as `{}(..)` with no space between the name and `(`", n))
                            .fix_join_next(e.span, "remove the space before `(`"));
                    }
                }
                Ok(t)
            }
            Stmt::Assign { id, target, op, ty, value, span } => {
                match &target.kind {
                    ExprKind::Name(n) => {
                        let vt = self.expr(value)?;
                        let ann = match ty {
                            Some(t) => Some(self.type_of_ast(t)?),
                            None => None,
                        };
                        let local = self.lookup_local(n);
                        let is_main = self.ctx().is_main;
                        if let Some(v) = local {
                            let info = self.cur().vars[v as usize].clone();
                            if info.captured {
                                return Err(Diag::new("E0412", format!("cannot assign to `{}`: it is captured by value from the enclosing scope", n), *span)
                                    .hint("lambdas cannot modify outer variables; return the new value instead (e.g. with fold)"));
                            }
                            if ann.is_some() && *op == AssignOp::Set {
                                return Err(Diag::new("E0413", format!("`{}` is already declared; a type annotation is only allowed on the first assignment", n), *span));
                            }
                            let rt = match op.bin() {
                                Some(b) => self.binop(b, info.ty.clone(), vt, *span)?,
                                None => vt,
                            };
                            // `x = value of another type` in the scope where x was declared: from
                            // here on `x` is a new variable (the old one keeps its type and value)
                            let same_scope = self.ctx().scopes.last().map(|s| s.get(n.as_str()) == Some(&v)).unwrap_or(false);
                            if *op == AssignOp::Set && same_scope {
                                let saved = self.sub.clone();
                                if self.sub.unify(&info.ty, &rt).is_err() {
                                    self.sub = saved;
                                    let nv = self.declare(n, rt);
                                    self.cur().assigns.insert(*id, AssignRes::Declare(nv));
                                    return Ok(Type::Unit);
                                }
                            }
                            self.unify_or(&info.ty, &rt, |s| {
                                let d = Diag::new("E0304", format!("cannot assign {} to `{}` of type {}", s.show(&rt), n, s.show(&info.ty)), *span);
                                if *op == AssignOp::Set {
                                    d.hint(format!("a variable may change its type only where it was first assigned (not inside a nested block or loop); use another name, e.g. `{}2`", n)).repair(format!("write `{}2=...` (a new name) and use `{}2` from there on", n, n))
                                } else {
                                    d
                                }
                            })?;
                            self.cur().assigns.insert(*id, AssignRes::Local(v));
                        } else if is_main && self.global_by_name.contains_key(n) && *op == AssignOp::Set {
                            let g = self.global_by_name[n];
                            let gt = self.globals[g as usize].ty.clone();
                            if let Some(a) = &ann {
                                self.unify_or(&gt, a, |_| Diag::new("E0304", "annotation mismatch", *span))?;
                            }
                            self.unify_or(&gt, &vt, |s| Diag::new("E0304", format!("cannot assign {} to `{}` of type {}", s.show(&vt), n, s.show(&gt)), *span))?;
                            self.cur().assigns.insert(*id, AssignRes::Global(g));
                        } else {
                            if *op != AssignOp::Set {
                                return Err(Diag::new("E0404", format!("`{}` is not defined yet", n), target.span).hint(format!("initialise it first: `{}=0`", n)));
                            }
                            let t = match ann {
                                Some(a) => {
                                    self.unify_or(&a, &vt, |s| Diag::new("E0304", format!("`{}` is declared as {} but the value is {}", n, s.show(&a), s.show(&vt)), *span))?;
                                    a
                                }
                                None => vt,
                            };
                            let v = self.declare(n, t);
                            self.cur().assigns.insert(*id, AssignRes::Declare(v));
                        }
                    }
                    _ => {
                        let lt = self.expr(target)?;
                        let vt = self.expr(value)?;
                        // root must be a modifiable local
                        let mut root = target;
                        while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &root.kind {
                            root = a;
                        }
                        match self.cur().names.get(&root.id).cloned() {
                            Some(NameRes::Local(v)) => {
                                if self.cur().vars[v as usize].captured {
                                    return Err(Diag::new("E0412", "cannot modify a captured variable inside a lambda", *span));
                                }
                            }
                            Some(NameRes::Global(_)) => {
                                return Err(Diag::new("E0414", "cannot modify a top-level constant from here", *span).hint("copy it into a local variable first"))
                            }
                            _ => return Err(Diag::new("E0210", "cannot assign to this expression", *span)),
                        }
                        let rt = match op.bin() {
                            Some(b) => self.binop(b, lt.clone(), vt, *span)?,
                            None => vt,
                        };
                        self.unify_or(&lt, &rt, |s| Diag::new("E0304", format!("cannot store {} into a slot of type {}", s.show(&rt), s.show(&lt)), *span))?;
                        self.cur().assigns.insert(*id, AssignRes::Place);
                    }
                }
                Ok(Type::Unit)
            }
        }
    }
}

/// Count top-level constant candidates: names assigned exactly once directly at top level
/// and never assigned anywhere else in top-level code.
fn mentions(e: &Expr, n: &str) -> bool {
    matches!(&e.kind, ExprKind::Name(m) if m == n) || e.children().into_iter().any(|c| mentions(c, n))
}

fn find_constants(items: &[Item]) -> (Vec<String>, HashSet<String>) {
    let mut top: HashMap<String, usize> = HashMap::new();
    let mut other: HashSet<String> = HashSet::new();
    let mut order = Vec::new();
    fn walk(e: &Expr, other: &mut HashSet<String>) {
        match &e.kind {
            ExprKind::Lambda(..) | ExprKind::MapPipe(..) | ExprKind::FilterPipe(..) => {
                if let ExprKind::MapPipe(a, _) | ExprKind::FilterPipe(a, _) = &e.kind {
                    walk(a, other);
                }
                return;
            }
            ExprKind::Block(stmts) => {
                for s in stmts {
                    match s {
                        Stmt::Assign { target, value, .. } => {
                            if let ExprKind::Name(n) = &target.kind {
                                other.insert(n.clone());
                            } else {
                                let mut r = target;
                                while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &r.kind {
                                    r = a;
                                }
                                if let ExprKind::Name(n) = &r.kind {
                                    other.insert(n.clone());
                                }
                            }
                            walk(target, other);
                            walk(value, other);
                        }
                        Stmt::Expr(x) => walk(x, other),
                    }
                }
                return;
            }
            ExprKind::For { idx, var, .. } => {
                other.insert(var.clone());
                if let Some(i) = idx {
                    other.insert(i.clone());
                }
            }
            _ => {}
        }
        for c in e.children() {
            walk(c, other);
        }
    }
    for it in items {
        if let Item::Stmt(s) = it {
            match s {
                Stmt::Assign { target, op, value, .. } => {
                    if let ExprKind::Name(n) = &target.kind {
                        if *op == AssignOp::Set {
                            if !top.contains_key(n) {
                                order.push(n.clone());
                            }
                            *top.entry(n.clone()).or_default() += 1;
                            // `gcd=gcd(a,b)`: the name in the value is the function, so this is
                            // an ordinary variable (a constant would refer to itself)
                            if mentions(value, n) {
                                other.insert(n.clone());
                            }
                        } else {
                            other.insert(n.clone());
                        }
                    } else {
                        let mut r = target;
                        while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &r.kind {
                            r = a;
                        }
                        if let ExprKind::Name(n) = &r.kind {
                            other.insert(n.clone());
                        }
                    }
                    walk(value, &mut other);
                }
                Stmt::Expr(e) => walk(e, &mut other),
            }
        }
    }
    let all: HashSet<String> = top.keys().cloned().chain(other.iter().cloned()).collect();
    (order.into_iter().filter(|n| top[n] == 1 && !other.contains(n)).collect(), all)
}

pub fn check(prog: &Program) -> Result<TypedProgram, Diag> {
    let mut funcs = Vec::new();
    let mut func_by_name = HashMap::new();
    let mut struct_defs = Vec::new();
    for it in &prog.items {
        match it {
            Item::Func(f) => {
                if func_by_name.contains_key(&f.name) {
                    return Err(Diag::new("E0407", format!("function `{}` is defined twice", f.name), f.span));
                }
                func_by_name.insert(f.name.clone(), funcs.len());
                funcs.push(f);
            }
            Item::Struct(s) => struct_defs.push(s),
            _ => {}
        }
    }
    let (consts, top_names) = find_constants(&prog.items);
    let mut ck = Checker {
        funcs,
        func_by_name,
        structs: vec![],
        struct_by_name: HashMap::new(),
        globals: vec![],
        global_by_name: HashMap::new(),
        top_names,
        sub: Subst::default(),
        insts: vec![],
        memo: HashMap::new(),
        stack: vec![],
        cons: vec![],
        instantiated: HashSet::new(),
        holes: vec![],
        state_ty: HashMap::new(),
    };
    for (i, s) in struct_defs.iter().enumerate() {
        if ck.struct_by_name.insert(s.name.clone(), i as u32).is_some() {
            return Err(Diag::new("E0407", format!("struct `{}` is defined twice", s.name), s.span));
        }
        ck.structs.push(StructInfo { name: s.name.clone(), fields: vec![] });
    }
    for (i, s) in struct_defs.iter().enumerate() {
        let mut fields = Vec::new();
        for (f, t) in &s.fields {
            let ty = ck.type_of_ast(t)?;
            if ty == Type::Struct(i as u32) {
                return Err(Diag::new("E0315", format!("struct `{}` contains itself directly", s.name), s.span).hint("use an array of it instead, e.g. `kids:[Node]`"));
            }
            fields.push((f.clone(), ty));
        }
        ck.structs[i].fields = fields;
    }
    for c in consts {
        let t = ck.sub.fresh();
        ck.global_by_name.insert(c.clone(), ck.globals.len() as u32);
        ck.globals.push(GlobalInfo { name: c, ty: t });
    }
    // main instance
    ck.insts.push(Instance {
        kind: InstKind::Main,
        name: "main".into(),
        params: vec![],
        captures: vec![],
        falls_off: false,
        filter_as_map: HashSet::new(),
        ret: Type::Unit,
        vars: vec![],
        types: HashMap::new(),
        names: HashMap::new(),
        calls: HashMap::new(),
        ufcs: HashSet::new(),
        assigns: HashMap::new(),
        lambdas: HashMap::new(),
        loops: HashMap::new(),
        canonical: 0,
        dry: false,
    });
    ck.stack.push(Ctx { inst: 0, scopes: vec![HashMap::new()], loop_depth: 0, ret: Type::Unit, is_main: true, parent: None, dry: false });
    for it in &prog.items {
        if let Item::Stmt(s) = it {
            ck.stmt(s)?;
        }
    }
    ck.solve(false)?;
    // Type-check functions that were never called (dry run): catches errors in unused code.
    for fi in 0..ck.funcs.len() {
        if !ck.instantiated.contains(&fi) {
            ck.stack.last_mut().unwrap().dry = true;
            let ps: Vec<Type> = (0..ck.funcs[fi].params.len()).map(|_| ck.sub.fresh()).collect();
            let span = ck.funcs[fi].span;
            ck.instantiate(fi, &ps, span)?;
            ck.stack.last_mut().unwrap().dry = false;
        }
    }
    ck.solve(true)?;
    ck.stack.pop();
    // finalize all types
    let sub = &ck.sub;
    for inst in ck.insts.iter_mut() {
        inst.ret = sub.finalize(&inst.ret);
        for v in inst.vars.iter_mut() {
            v.ty = sub.finalize(&v.ty);
        }
        for t in inst.types.values_mut() {
            *t = sub.finalize(t);
        }
    }
    for g in ck.globals.iter_mut() {
        g.ty = sub.finalize(&g.ty);
    }
    // dedup function instances by final signature
    let mut canon: HashMap<(usize, Vec<Type>), InstId> = HashMap::new();
    for i in 0..ck.insts.len() {
        if let InstKind::Func(fi) = ck.insts[i].kind {
            let key = (fi, ck.insts[i].params.iter().map(|&p| ck.insts[i].vars[p as usize].ty.clone()).collect::<Vec<_>>());
            let c = *canon.entry(key).or_insert(i as InstId);
            ck.insts[i].canonical = c;
        }
    }
    let func_names: Vec<String> = ck.funcs.iter().map(|f| f.name.clone()).collect();
    let sn: Vec<String> = ck.structs.iter().map(|s| s.name.clone()).collect();
    let mut holes = Vec::new();
    for (span, name, t, locals) in &ck.holes {
        let want = ck.sub.resolve(t);
        let fits = |ty: &Type| -> bool {
            let r = ck.sub.resolve(ty);
            !want.is_concrete() || !r.is_concrete() || r == want
        };
        let ls: Vec<String> = locals.iter().filter(|(_, ty)| fits(ty)).map(|(n, ty)| format!("{}:{}", n, ck.sub.finalize(ty).display(&sn))).collect();
        let mut fs: Vec<String> = Vec::new();
        for inst in &ck.insts {
            if let InstKind::Func(_) = inst.kind {
                let ret = ck.sub.resolve(&inst.ret);
                if want.is_concrete() && ret == want && !inst.dry {
                    let sig = format!("{}({})", inst.name, inst.params.iter().map(|&p| ck.sub.finalize(&inst.vars[p as usize].ty).display(&sn)).collect::<Vec<_>>().join(","));
                    if !fs.contains(&sig) {
                        fs.push(sig);
                    }
                }
            }
        }
        let wd = want.display(&sn);
        if want.is_concrete() {
            for b in crate::builtins::ALL {
                if b.signature().ends_with(&format!("->{}", wd)) {
                    fs.push(format!("{}{}", b.name(), b.signature()));
                }
            }
        }
        holes.push(HoleInfo { span: *span, name: name.clone(), expected: if want.is_concrete() { wd } else { "any type (unconstrained)".into() }, locals: ls, functions: fs });
    }
    Ok(TypedProgram { holes, insts: ck.insts, structs: ck.structs, globals: ck.globals, main: 0, func_names })
}
