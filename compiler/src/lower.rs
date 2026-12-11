//! Typed AST → Deem IR. SSA is built directly with the algorithm of
//! Braun et al., "Simple and Efficient Construction of Static Single
//! Assignment Form" (CC 2013): variables are read/written per block, φ-nodes
//! are block parameters, trivial φs are removed at the end.

use crate::ast::*;
use crate::builtins::Builtin;
use crate::ir::*;
use crate::typeck::{AssignRes, CallTarget, InstId, InstKind, Instance, NameRes, TypedProgram};
use crate::types::Type;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

struct ModB<'a> {
    tp: &'a TypedProgram,
    /// constants read by some function other than `main` (only those need a global slot)
    shared_globals: HashSet<u32>,
    fid_of: HashMap<InstId, FuncId>,
    funcs: Vec<Option<Function>>,
    work: Vec<(InstId, FuncId)>,
}

impl<'a> ModB<'a> {
    fn func_for(&mut self, inst: InstId) -> FuncId {
        let c = self.tp.insts[inst as usize].canonical;
        if let Some(&f) = self.fid_of.get(&c) {
            return f;
        }
        let f = self.funcs.len() as FuncId;
        self.funcs.push(None);
        self.fid_of.insert(c, f);
        self.work.push((c, f));
        f
    }
}

pub fn lower(tp: &TypedProgram, defs: &HashMap<String, &FuncDef>, main_items: &[&Stmt], lambdas: &HashMap<ExprId, &Expr>) -> Module {
    let mut shared_globals = HashSet::new();
    for inst in &tp.insts {
        if inst.kind != InstKind::Main {
            for r in inst.names.values() {
                if let NameRes::Global(g) = r {
                    shared_globals.insert(*g);
                }
            }
        }
    }
    let mut m = ModB { tp, shared_globals, fid_of: HashMap::new(), funcs: vec![], work: vec![] };
    let entry = m.func_for(tp.main);
    while let Some((inst, fid)) = m.work.pop() {
        let f = lower_inst(&mut m, inst, defs, main_items, lambdas);
        m.funcs[fid as usize] = Some(f);
    }
    let sn = tp.struct_names();
    let _ = sn;
    Module {
        funcs: m.funcs.into_iter().map(|f| f.unwrap()).collect(),
        structs: tp.structs.iter().map(|s| StructDesc { name: s.name.clone(), fields: s.fields.clone() }).collect(),
        globals: tp.globals.iter().map(|g| (g.name.clone(), g.ty.clone())).collect(),
        entry,
    }
}

struct FB<'a, 'm> {
    m: &'m mut ModB<'a>,
    inst: &'a Instance,
    f: Function,
    cur: BlockId,
    done: Vec<bool>,
    defs: HashMap<(u32, BlockId), ValueId>,
    incomplete: HashMap<BlockId, Vec<(u32, ValueId)>>,
    sealed: Vec<bool>,
    preds: Vec<Vec<BlockId>>,
    synth: Vec<Type>,
    loops: Vec<(BlockId, BlockId, u32)>,
    try_depth: u32,
    phis: HashSet<ValueId>,
    /// main only: SSA value of each constant after its (top-level, dominating) assignment
    global_vals: HashMap<u32, ValueId>,
}

fn lower_inst(m: &mut ModB, id: InstId, defs: &HashMap<String, &FuncDef>, main_items: &[&Stmt], lambdas: &HashMap<ExprId, &Expr>) -> Function {
    let tp = m.tp;
    let inst = &tp.insts[id as usize];
    let f = Function {
        name: if inst.kind == InstKind::Main {
            "main".into()
        } else if let InstKind::Func(_) = inst.kind {
            let sn = tp.struct_names();
            let ps: Vec<String> = inst.params.iter().map(|&p| inst.vars[p as usize].ty.display(&sn)).collect();
            if ps.iter().all(|p| p == "int") || ps.is_empty() {
                format!("{}", inst.name)
            } else {
                format!("{}<{}>", inst.name, ps.join(","))
            }
        } else {
            inst.name.clone()
        },
        params: vec![],
        ret: inst.ret.clone(),
        blocks: vec![],
        value_types: vec![],
        ncaptures: inst.captures.len(),
        pure: false,
        heavy: false,
        may_trap: true,
        uses_try: false,
        memo: false,
    };
    let mut b = FB {
        m,
        inst,
        f,
        cur: 0,
        done: vec![],
        defs: HashMap::new(),
        incomplete: HashMap::new(),
        sealed: vec![],
        preds: vec![],
        synth: vec![],
        loops: vec![],
        try_depth: 0,
        phis: HashSet::new(),
        global_vals: HashMap::new(),
    };
    let entry = b.new_block();
    b.seal(entry);
    b.cur = entry;
    // parameters: captures first (lambdas), then declared params
    for &(_, cv) in &inst.captures {
        let t = b.var_ty(cv);
        let p = b.f.new_value(t);
        b.f.blocks[0].params.push(p);
        b.f.params.push(p);
        b.write_var(cv, p);
    }
    for &pv in &inst.params {
        let t = b.var_ty(pv);
        let p = b.f.new_value(t);
        b.f.blocks[0].params.push(p);
        b.f.params.push(p);
        b.write_var(pv, p);
    }
    let result = match &inst.kind {
        InstKind::Main => {
            for (i, s) in main_items.iter().enumerate() {
                let v = b.stmt(s);
                // notebook rule: a program ending in a bare value prints it (`xs|sum` ≡ `print(xs|sum)`)
                if i + 1 == main_items.len() {
                    if let Stmt::Expr(e) = s {
                        if !matches!(b.ty(e), Type::Unit | Type::Never) {
                            // arrays and maps use the result display (items by spaces, rows on lines)
                            let shown = matches!(b.ty(e), Type::Array(_) | Type::Map(..) | Type::Tuple(_));
                            b.emit_void(Op::CallB(if shown { Builtin::Show } else { Builtin::Print }, vec![v]));
                        }
                    }
                }
            }
            b.unit()
        }
        InstKind::Func(_) => {
            let def = defs[&inst.name];
            let v = b.expr(&def.body);
            if inst.falls_off && !b.done[b.cur as usize] {
                let msg = b.cstr(&format!("`{}` reached its end without `^` returning a value", inst.name));
                b.emit_void(Op::CallB(Builtin::Fail, vec![msg]));
                let u = b.emit(Op::Undef, inst.ret.clone());
                b.term(Term::Ret(u));
            }
            v
        }
        InstKind::Lambda { expr, .. } => {
            let e = lambdas[expr];
            match &e.kind {
                ExprKind::Lambda(_, body) | ExprKind::MapPipe(_, body) | ExprKind::FilterPipe(_, body) => b.expr(body),
                _ => unreachable!(),
            }
        }
    };
    if !b.done[b.cur as usize] {
        b.term(Term::Ret(result));
    }
    b.finish()
}

impl<'a, 'm> FB<'a, 'm> {
    // ------------------------------------------------------- block helpers
    fn new_block(&mut self) -> BlockId {
        self.f.blocks.push(Block { params: vec![], insts: vec![], term: Term::Unreachable, term_kill: 0 });
        self.done.push(false);
        self.sealed.push(false);
        self.preds.push(vec![]);
        (self.f.blocks.len() - 1) as BlockId
    }
    fn term(&mut self, t: Term) {
        let b = self.cur;
        if self.done[b as usize] {
            return;
        }
        for s in t.succs() {
            self.preds[s as usize].push(b);
        }
        self.f.blocks[b as usize].term = t;
        self.done[b as usize] = true;
    }
    /// After a diverging construct, continue emitting into a fresh unreachable block.
    fn dead(&mut self) {
        let d = self.new_block();
        self.seal(d);
        self.cur = d;
    }
    fn emit(&mut self, op: Op, t: Type) -> ValueId {
        let v = self.f.new_value(t);
        self.f.blocks[self.cur as usize].insts.push(Inst { dst: v, op, kill: 0 });
        v
    }
    fn emit_void(&mut self, op: Op) {
        self.f.blocks[self.cur as usize].insts.push(Inst { dst: NO_VALUE, op, kill: 0 });
    }
    fn unit(&mut self) -> ValueId {
        self.emit(Op::Const(Const::Unit), Type::Unit)
    }
    fn cint(&mut self, v: i64) -> ValueId {
        self.emit(Op::Const(Const::Int(v)), Type::Int)
    }
    fn cstr(&mut self, s: &str) -> ValueId {
        self.emit(Op::Const(Const::Str(Arc::from(s))), Type::Str)
    }
    /// Evaluate `e` as a condition: numbers compare with 0, str/array/map test non-empty.
    fn cond(&mut self, e: &Expr) -> ValueId {
        let v = self.expr(e);
        let t = self.ty(e);
        self.truth(v, &t)
    }
    fn truth(&mut self, v: ValueId, t: &Type) -> ValueId {
        match t {
            Type::Int => {
                let z = self.cint(0);
                self.binop(BinOp::Ne, &Type::Int, &Type::Int, v, z)
            }
            Type::Float => {
                let z = self.emit(Op::Const(Const::Float(0.0)), Type::Float);
                self.binop(BinOp::Ne, &Type::Float, &Type::Float, v, z)
            }
            Type::Str | Type::Array(_) | Type::Map(..) => {
                let n = self.emit(Op::CallB(Builtin::Len, vec![v]), Type::Int);
                let z = self.cint(0);
                self.binop(BinOp::Gt, &Type::Int, &Type::Int, n, z)
            }
            Type::Any => self.emit(Op::CallB(Builtin::Bool, vec![v]), Type::Bool),
            _ => v,
        }
    }
    /// Branch value of `c?a:b`: converted with str(..) when the other branch is text.
    fn branch(&mut self, e: &Expr, want: &Type) -> ValueId {
        let v = self.expr(e);
        let t = self.ty(e);
        if *want == Type::Str && matches!(t, Type::Int | Type::Float | Type::Bool) {
            self.emit(Op::CallB(Builtin::Str, vec![v]), Type::Str)
        } else if *want == Type::Str && matches!(t, Type::Array(_) | Type::Tuple(_)) {
            let sep = self.cstr(" ");
            self.emit(Op::CallB(Builtin::Join, vec![v, sep]), Type::Str)
        } else {
            v
        }
    }
    /// A range bound: float bounds are truncated to int (`2..sqrt(n)`).
    fn bound(&mut self, e: &Expr) -> ValueId {
        let v = self.expr(e);
        if self.ty(e) == Type::Float {
            self.emit(Op::CallB(Builtin::Int, vec![v]), Type::Int)
        } else {
            v
        }
    }
    fn ty(&self, e: &Expr) -> Type {
        self.inst.types.get(&e.id).cloned().unwrap_or(Type::Unit)
    }

    // --------------------------------------------------------------- SSA
    fn var_ty(&self, v: u32) -> Type {
        let n = self.inst.vars.len() as u32;
        if v < n {
            self.inst.vars[v as usize].ty.clone()
        } else {
            self.synth[(v - n) as usize].clone()
        }
    }
    fn synth_var(&mut self, t: Type) -> u32 {
        self.synth.push(t);
        (self.inst.vars.len() + self.synth.len() - 1) as u32
    }
    fn write_var(&mut self, v: u32, val: ValueId) {
        self.defs.insert((v, self.cur), val);
    }
    fn read(&mut self, v: u32) -> ValueId {
        let b = self.cur;
        self.read_var(v, b)
    }
    fn read_var(&mut self, v: u32, b: BlockId) -> ValueId {
        if let Some(&x) = self.defs.get(&(v, b)) {
            return x;
        }
        let t = self.var_ty(v);
        let val = if !self.sealed[b as usize] {
            let p = self.f.new_value(t);
            self.f.blocks[b as usize].params.push(p);
            self.phis.insert(p);
            self.incomplete.entry(b).or_default().push((v, p));
            p
        } else if self.preds[b as usize].is_empty() {
            let u = self.f.new_value(t);
            self.f.blocks[b as usize].insts.insert(0, Inst { dst: u, op: Op::Undef, kill: 0 });
            u
        } else if self.preds[b as usize].len() == 1 {
            let p = self.preds[b as usize][0];
            self.read_var(v, p)
        } else {
            let p = self.f.new_value(t);
            self.f.blocks[b as usize].params.push(p);
            self.phis.insert(p);
            self.defs.insert((v, b), p);
            self.add_phi_operands(v, b);
            p
        };
        self.defs.insert((v, b), val);
        val
    }
    fn add_phi_operands(&mut self, v: u32, b: BlockId) {
        let preds = self.preds[b as usize].clone();
        for p in preds {
            let val = self.read_var(v, p);
            let term = &mut self.f.blocks[p as usize].term;
            let succs = term.succs();
            let k = succs.iter().position(|&s| s == b).unwrap();
            args_mut(term, k).push(val);
        }
    }
    fn seal(&mut self, b: BlockId) {
        if self.sealed[b as usize] {
            return;
        }
        self.sealed[b as usize] = true;
        if let Some(list) = self.incomplete.remove(&b) {
            for (v, _p) in list {
                self.add_phi_operands(v, b);
            }
        }
    }

    fn finish(mut self) -> Function {
        // trivial φ removal (iterated)
        let mut alias: HashMap<ValueId, ValueId> = HashMap::new();
        fn res(alias: &HashMap<ValueId, ValueId>, mut v: ValueId) -> ValueId {
            while let Some(&a) = alias.get(&v) {
                v = a;
            }
            v
        }
        let preds = self.f.preds();
        let mut undef: Option<ValueId> = None;
        loop {
            let mut changed = false;
            for bi in 0..self.f.blocks.len() {
                let mut k = self.f.blocks[bi].params.len();
                while k > 0 {
                    k -= 1;
                    let p = self.f.blocks[bi].params[k];
                    if !self.phis.contains(&p) {
                        continue;
                    }
                    let mut same: Option<ValueId> = None;
                    let mut trivial = true;
                    for &pr in &preds[bi] {
                        let term = &self.f.blocks[pr as usize].term;
                        let e = term.succs().iter().position(|&s| s as usize == bi).unwrap();
                        let o = res(&alias, term.args_for(e)[k]);
                        if o == p || Some(o) == same {
                            continue;
                        }
                        if same.is_some() {
                            trivial = false;
                            break;
                        }
                        same = Some(o);
                    }
                    if !trivial {
                        continue;
                    }
                    let target = match same {
                        Some(s) => s,
                        None => *undef.get_or_insert_with(|| {
                            let t = self.f.value_types[p as usize].clone();
                            let u = self.f.new_value(t);
                            self.f.blocks[0].insts.insert(0, Inst { dst: u, op: Op::Undef, kill: 0 });
                            u
                        }),
                    };
                    alias.insert(p, target);
                    self.f.blocks[bi].params.remove(k);
                    for &pr in &preds[bi] {
                        let term = &mut self.f.blocks[pr as usize].term;
                        let e = term.succs().iter().position(|&s| s as usize == bi).unwrap();
                        args_mut(term, e).remove(k);
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        if !alias.is_empty() {
            for b in self.f.blocks.iter_mut() {
                for i in b.insts.iter_mut() {
                    i.op.map_operands(&mut |v| res(&alias, v));
                }
                b.term.map_operands(&mut |v| res(&alias, v));
            }
        }
        self.f
    }

    // -------------------------------------------------------- statements
    fn stmt(&mut self, s: &Stmt) -> ValueId {
        match s {
            Stmt::Expr(e) => self.expr(e),
            Stmt::Assign { id, target, op, value, .. } => {
                let res = self.inst.assigns.get(id).cloned();
                match res {
                    Some(AssignRes::Declare(v)) => {
                        let val = self.expr(value);
                        self.write_var(v, val);
                    }
                    Some(AssignRes::Local(v)) => {
                        let val = self.expr(value);
                        let val = match op.bin() {
                            Some(b) => {
                                let old = self.read(v);
                                let t = self.var_ty(v);
                                let vt = self.ty(value);
                                self.binop(b, &t, &vt, old, val)
                            }
                            None => val,
                        };
                        self.write_var(v, val);
                    }
                    Some(AssignRes::Global(g)) => {
                        let val = self.expr(value);
                        if self.m.shared_globals.contains(&g) {
                            self.emit_void(Op::SetGlobal(g, val));
                        }
                        // constants are assigned once at top level, so this value dominates all later main code
                        self.global_vals.insert(g, val);
                    }
                    Some(AssignRes::Place) => self.store_place(target, *op, value),
                    None => {}
                }
                self.unit()
            }
        }
    }

    fn store_place(&mut self, target: &Expr, op: AssignOp, value: &Expr) {
        // collect the path root[e0][e1].f2...
        let mut chain: Vec<&Expr> = Vec::new();
        let mut r = target;
        while let ExprKind::Index(a, _) | ExprKind::Field(a, _) = &r.kind {
            chain.push(r);
            r = a;
        }
        chain.reverse();
        let Some(NameRes::Local(root)) = self.inst.names.get(&r.id).cloned() else { return };
        let mut path = Vec::new();
        for e in &chain {
            match &e.kind {
                ExprKind::Index(_, i) => {
                    let iv = self.expr(i);
                    path.push(PathElem::Index(iv));
                }
                ExprKind::Field(a, name) => match self.ty(a) {
                    Type::Struct(si) => {
                        let fi = self.m.tp.structs[si as usize].fields.iter().position(|f| &f.0 == name).unwrap() as u32;
                        path.push(PathElem::Field(fi));
                    }
                    _ => {
                        let k = self.cstr(name);
                        path.push(PathElem::Index(k));
                    }
                },
                _ => unreachable!(),
            }
        }
        let val = self.expr(value);
        let newv = match op.bin() {
            Some(b) => {
                // read the old element through the same path
                let mut cur = self.read(root);
                for (k, pe) in path.iter().enumerate() {
                    let t = self.ty(chain[k]);
                    cur = match pe {
                        PathElem::Index(i) => self.emit(Op::Index(cur, *i), t),
                        PathElem::Field(fi) => self.emit(Op::Field(cur, *fi), t),
                    };
                }
                let t = self.ty(target);
                let vt = self.ty(value);
                self.binop(b, &t, &vt, cur, val)
            }
            None => val,
        };
        let rv = self.read(root);
        let rt = self.var_ty(root);
        let nr = self.emit(Op::SetPath(rv, path, newv), rt);
        self.write_var(root, nr);
    }

    // ------------------------------------------------------- expressions
    fn binop(&mut self, op: BinOp, lt: &Type, rt: &Type, a: ValueId, b: ValueId) -> ValueId {
        use BinK::*;
        // int with float: the int side is converted (`sum(xs)/n`)
        let (mut a, mut b, mut lt, mut rt) = (a, b, lt.clone(), rt.clone());
        if lt == Type::Int && rt == Type::Float {
            a = self.emit(Op::Un(UnK::IToF, a), Type::Float);
            lt = Type::Float;
        } else if lt == Type::Float && rt == Type::Int {
            b = self.emit(Op::Un(UnK::IToF, b), Type::Float);
            rt = Type::Float;
        }
        let (lt, rt) = (&lt, &rt);
        let t = if *lt == Type::Never { rt.clone() } else { lt.clone() };
        let c = |op: BinOp| match op {
            BinOp::Eq => Cmp::Eq,
            BinOp::Ne => Cmp::Ne,
            BinOp::Lt => Cmp::Lt,
            BinOp::Le => Cmp::Le,
            BinOp::Gt => Cmp::Gt,
            _ => Cmp::Ge,
        };
        let k = match (op, &t) {
            (BinOp::Add, Type::Int) => IAdd,
            (BinOp::Add, Type::Float) => FAdd,
            (BinOp::Add, Type::Str) => SAdd,
            (BinOp::Add, Type::Array(_)) => AAdd,
            (BinOp::Sub, Type::Float) => FSub,
            (BinOp::Sub, _) => ISub,
            (BinOp::Mul, Type::Float) => FMul,
            (BinOp::Mul, _) => IMul,
            (BinOp::Div, Type::Float) => FDiv,
            (BinOp::Div, _) => IDiv,
            (BinOp::Mod, Type::Float) => FMod,
            (BinOp::Mod, _) => IMod,
            (BinOp::Pow, Type::Float) => FPow,
            (BinOp::Pow, _) => IPow,
            (o, Type::Int) if o.is_cmp() => ICmp(c(o)),
            (o, Type::Float) if o.is_cmp() => FCmp(c(o)),
            (o, Type::Str) if o.is_cmp() => SCmp(c(o)),
            (o, Type::Bool) if o.is_cmp() && !matches!(o, BinOp::Eq | BinOp::Ne) => ICmp(c(o)),
            (BinOp::Eq, _) => Eq,
            (BinOp::Ne, _) => Ne,
            (o, _) => Ord(c(o)),
        };
        let rty = if op.is_cmp() { Type::Bool } else { t };
        self.emit(Op::Bin(k, a, b), rty)
    }

    fn expr(&mut self, e: &Expr) -> ValueId {
        let v = self.expr_inner(e);
        if self.ty(e) == Type::Never && !self.done[self.cur as usize] {
            self.term(Term::Unreachable);
        }
        if self.done[self.cur as usize] {
            self.dead();
            let t = self.ty(e);
            return self.emit(Op::Undef, if t == Type::Never { Type::Unit } else { t });
        }
        v
    }

    fn closure_for(&mut self, lid: InstId) -> ValueId {
        let fid = self.m.func_for(lid);
        let caps = self.m.tp.insts[lid as usize].captures.clone();
        let vals: Vec<ValueId> = caps.iter().map(|&(pv, _)| self.read(pv)).collect();
        let lt = &self.m.tp.insts[lid as usize];
        let ft = Type::Func(lt.params.iter().map(|&p| lt.vars[p as usize].ty.clone()).collect(), Box::new(lt.ret.clone()));
        self.emit(Op::Closure(fid, vals), ft)
    }

    fn expr_inner(&mut self, e: &Expr) -> ValueId {
        use ExprKind::*;
        let t = self.ty(e);
        match &e.kind {
            Int(v) => {
                if t == Type::Float {
                    self.emit(Op::Const(Const::Float(*v as f64)), Type::Float)
                } else {
                    self.cint(*v)
                }
            }
            Float(v) => self.emit(Op::Const(Const::Float(*v)), Type::Float),
            Bool(v) => self.emit(Op::Const(Const::Bool(*v)), Type::Bool),
            Str(segs) => {
                if segs.len() == 1 {
                    if let StrSeg::Lit(s) = &segs[0] {
                        return self.cstr(s);
                    }
                }
                let mut parts = Vec::new();
                for s in segs {
                    match s {
                        StrSeg::Lit(l) => parts.push(self.cstr(l)),
                        StrSeg::Expr(x) => {
                            let v = self.expr(x);
                            if self.ty(x) == Type::Str {
                                parts.push(v)
                            } else {
                                parts.push(self.emit(Op::Un(UnK::ToStr, v), Type::Str))
                            }
                        }
                    }
                }
                self.emit(Op::Concat(parts), Type::Str)
            }
            TypedHole(_) => self.emit(Op::Undef, t),
            Name(_) | Hole => match self.inst.names.get(&e.id).cloned() {
                Some(NameRes::Local(v)) => self.read(v),
                Some(NameRes::Global(g)) => match self.global_vals.get(&g) {
                    Some(&v) => v,
                    None => self.emit(Op::Global(g), t),
                },
                Some(NameRes::FuncValue(id)) => {
                    let fid = self.m.func_for(id);
                    self.emit(Op::Closure(fid, vec![]), t)
                }
                Some(NameRes::Pi) => self.emit(Op::Const(Const::Float(std::f64::consts::PI)), Type::Float),
                None => self.emit(Op::Undef, t),
            },
            Array(xs) => {
                let vs: Vec<ValueId> = xs.iter().map(|x| self.expr(x)).collect();
                self.emit(Op::Array(vs), t)
            }
            Map(kv) => {
                let mut vs = Vec::new();
                for (k, v) in kv {
                    vs.push(self.expr(k));
                    vs.push(self.expr(v));
                }
                self.emit(Op::MapLit(vs), t)
            }
            Unary(op, x) => {
                let v = if *op == UnOp::Not { self.cond(x) } else { self.expr(x) };
                let k = match (op, &t) {
                    (UnOp::Not, _) => UnK::Not,
                    (UnOp::Neg, Type::Float) => UnK::FNeg,
                    _ => UnK::INeg,
                };
                self.emit(Op::Un(k, v), t)
            }
            Binary(BinOp::And, a, b) | Binary(BinOp::Or, a, b) => {
                let is_and = matches!(e.kind, Binary(BinOp::And, ..));
                let av = self.cond(a);
                let shortc = self.emit(Op::Const(Const::Bool(!is_and)), Type::Bool);
                let rhs = self.new_block();
                let join = self.new_block();
                let jp = self.f.new_value(Type::Bool);
                self.f.blocks[join as usize].params.push(jp);
                if is_and {
                    self.term(Term::Br(av, rhs, vec![], join, vec![shortc]));
                } else {
                    self.term(Term::Br(av, join, vec![shortc], rhs, vec![]));
                }
                self.seal(rhs);
                self.cur = rhs;
                let bv = self.cond(b);
                self.term(Term::Jump(join, vec![bv]));
                self.seal(join);
                self.cur = join;
                jp
            }
            Binary(op, a, b) => {
                let av = self.expr(a);
                let bv = self.expr(b);
                let (lt, rt) = (self.ty(a), self.ty(b));
                self.binop(*op, &lt, &rt, av, bv)
            }
            Range(a, b) => {
                let av = self.bound(a);
                let bv = self.bound(b);
                self.emit(Op::Range(av, bv), Type::Range)
            }
            Cond(c, a, b) => {
                let cv = self.cond(c);
                let then_b = self.new_block();
                let else_b = self.new_block();
                let join = self.new_block();
                let has_val = b.is_some() && !matches!(t, Type::Unit | Type::Never);
                let jp = if has_val {
                    let p = self.f.new_value(t.clone());
                    self.f.blocks[join as usize].params.push(p);
                    Some(p)
                } else {
                    None
                };
                self.term(Term::Br(cv, then_b, vec![], else_b, vec![]));
                self.seal(then_b);
                self.seal(else_b);
                self.cur = then_b;
                let av = if has_val { self.branch(a, &t) } else { self.expr(a) };
                self.term(Term::Jump(join, if has_val { vec![av] } else { vec![] }));
                self.cur = else_b;
                if let Some(b) = b {
                    let bv = if has_val { self.branch(b, &t) } else { self.expr(b) };
                    self.term(Term::Jump(join, if has_val { vec![bv] } else { vec![] }));
                } else {
                    self.term(Term::Jump(join, vec![]));
                }
                self.seal(join);
                self.cur = join;
                match jp {
                    Some(p) => p,
                    None => self.unit(),
                }
            }
            // `m[k] ?? <literal>` on a map: one lookup with a default instead of a try region
            // (the default cannot fail or have effects, so evaluating it first is unobservable)
            Fallback(a, b)
                if matches!(&b.kind, Int(_) | Float(_) | Bool(_))
                    && matches!(&a.kind, Index(m, _) if matches!(self.ty(m), Type::Map(..)))
                    && !matches!(t, Type::Unit | Type::Never) =>
            {
                let Index(m, k) = &a.kind else { unreachable!() };
                let mv = self.expr(m);
                let kv = self.expr(k);
                let dv = self.expr(b);
                self.emit(Op::CallB(Builtin::Getor, vec![mv, kv, dv]), t)
            }
            Fallback(a, b) => {
                self.f.uses_try = true;
                let body = self.new_block();
                let handler = self.new_block();
                let join = self.new_block();
                let has_val = !matches!(t, Type::Unit | Type::Never);
                let jp = if has_val {
                    let p = self.f.new_value(t.clone());
                    self.f.blocks[join as usize].params.push(p);
                    Some(p)
                } else {
                    None
                };
                self.term(Term::TryEnter(body, handler));
                self.seal(body);
                self.seal(handler);
                self.cur = body;
                self.try_depth += 1;
                let av = self.expr(a);
                self.try_depth -= 1;
                self.emit_void(Op::TryExit);
                self.term(Term::Jump(join, if has_val { vec![av] } else { vec![] }));
                self.cur = handler;
                let bv = self.expr(b);
                self.term(Term::Jump(join, if has_val { vec![bv] } else { vec![] }));
                self.seal(join);
                self.cur = join;
                match jp {
                    Some(p) => p,
                    None => self.unit(),
                }
            }
            Call { callee, args, .. } => self.call(e, callee, args),
            Index(a, i) => {
                let av = self.expr(a);
                let iv = self.expr(i);
                self.emit(Op::Index(av, iv), t)
            }
            Field(a, name) => {
                let av = self.expr(a);
                match self.ty(a) {
                    Type::Struct(si) => {
                        let fi = self.m.tp.structs[si as usize].fields.iter().position(|f| &f.0 == name).unwrap_or(0) as u32;
                        self.emit(Op::Field(av, fi), t)
                    }
                    _ => {
                        let k = self.cstr(name);
                        self.emit(Op::Index(av, k), t)
                    }
                }
            }
            Lambda(..) => match self.inst.lambdas.get(&e.id).copied() {
                Some(lid) => self.closure_for(lid),
                None => self.emit(Op::Undef, t),
            },
            MapPipe(xs, _) | FilterPipe(xs, _) => {
                if let Some(v) = self.fused(None, e, &t) {
                    return v;
                }
                let cv = self.expr(xs);
                let lid = self.inst.lambdas[&e.id];
                let clo = self.closure_for(lid);
                let b = if matches!(e.kind, MapPipe(..)) || self.inst.filter_as_map.contains(&e.id) { Builtin::Map } else { Builtin::Filter };
                self.emit(Op::CallB(b, vec![cv, clo]), t)
            }
            Block(stmts) => {
                let mut last = None;
                for s in stmts {
                    last = Some(self.stmt(s));
                }
                match (last, stmts.last()) {
                    (Some(v), Some(Stmt::Expr(_))) => v,
                    _ => self.unit(),
                }
            }
            While(c, body) => {
                let header = self.new_block();
                self.term(Term::Jump(header, vec![]));
                self.cur = header;
                let exit = self.new_block();
                if let Some(c) = c {
                    let cv = self.cond(c);
                    let bb = self.new_block();
                    self.term(Term::Br(cv, bb, vec![], exit, vec![]));
                    self.seal(bb);
                    self.cur = bb;
                }
                self.loops.push((header, exit, self.try_depth));
                self.expr(body);
                self.loops.pop();
                self.term(Term::Jump(header, vec![]));
                self.seal(header);
                self.seal(exit);
                self.cur = exit;
                self.unit()
            }
            For { iter, body, .. } => {
                let (iv, vv) = self.inst.loops[&e.id];
                let it = self.ty(iter);
                let (lo, hi, arr) = if let Range(a, b) = &iter.kind {
                    (self.bound(a), self.bound(b), None)
                } else if it == Type::Range {
                    let r = self.expr(iter);
                    (self.emit(Op::Un(UnK::RangeLo, r), Type::Int), self.emit(Op::Un(UnK::RangeHi, r), Type::Int), None)
                } else {
                    let c = self.expr(iter);
                    let arr = if matches!(it, Type::Array(_)) {
                        c
                    } else {
                        let et = self.var_ty(vv);
                        self.emit(Op::Un(UnK::IterArr, c), Type::arr(et))
                    };
                    let n = self.emit(Op::CallB(Builtin::Len, vec![arr]), Type::Int);
                    (self.cint(0), n, Some(arr))
                };
                let ctr = self.synth_var(Type::Int);
                self.write_var(ctr, lo);
                let header = self.new_block();
                self.term(Term::Jump(header, vec![]));
                self.cur = header;
                let i = self.read(ctr);
                let cv = self.emit(Op::Bin(BinK::ICmp(Cmp::Lt), i, hi), Type::Bool);
                let bb = self.new_block();
                let exit = self.new_block();
                self.term(Term::Br(cv, bb, vec![], exit, vec![]));
                self.seal(bb);
                self.cur = bb;
                match arr {
                    Some(a) => {
                        let et = self.var_ty(vv);
                        let x = self.emit(Op::Index(a, i), et);
                        self.write_var(vv, x);
                        if let Some(iv) = iv {
                            self.write_var(iv, i);
                        }
                    }
                    None => {
                        self.write_var(vv, i);
                        if let Some(iv) = iv {
                            let d = self.emit(Op::Bin(BinK::ISub, i, lo), Type::Int);
                            self.write_var(iv, d);
                        }
                    }
                }
                let latch = self.new_block();
                self.loops.push((latch, exit, self.try_depth));
                self.expr(body);
                self.loops.pop();
                self.term(Term::Jump(latch, vec![]));
                self.seal(latch);
                self.cur = latch;
                let i2 = self.read(ctr);
                let one = self.cint(1);
                let n2 = self.emit(Op::Bin(BinK::IAdd, i2, one), Type::Int);
                self.write_var(ctr, n2);
                self.term(Term::Jump(header, vec![]));
                self.seal(header);
                self.seal(exit);
                self.cur = exit;
                self.unit()
            }
            Break | Continue => {
                let (cont, exit, depth) = *self.loops.last().unwrap();
                for _ in depth..self.try_depth {
                    self.emit_void(Op::TryExit);
                }
                let target = if matches!(e.kind, Break) { exit } else { cont };
                self.term(Term::Jump(target, vec![]));
                self.unit()
            }
            Return(v) => {
                let val = match v {
                    Some(v) => self.expr(v),
                    None => self.unit(),
                };
                self.term(Term::Ret(val));
                self.unit()
            }
        }
    }

    fn call(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> ValueId {
        let t = self.ty(e);
        let target = self.inst.calls.get(&e.id).cloned();
        let ufcs = self.inst.ufcs.contains(&e.id);
        let mut arg_exprs: Vec<&Expr> = Vec::new();
        if ufcs {
            if let ExprKind::Field(base, _) = &callee.kind {
                arg_exprs.push(base);
            }
        }
        arg_exprs.extend(args.iter());
        match target {
            Some(CallTarget::Builtin(b)) => self.builtin(b, &arg_exprs, t),
            Some(CallTarget::Inst(id)) => {
                let vs: Vec<ValueId> = arg_exprs.iter().map(|a| self.expr(a)).collect();
                let fid = self.m.func_for(id);
                self.emit(Op::Call(fid, vs), t)
            }
            Some(CallTarget::Ctor(si)) => {
                let vs: Vec<ValueId> = arg_exprs.iter().map(|a| self.expr(a)).collect();
                self.emit(Op::Struct(si, vs), t)
            }
            Some(CallTarget::Indirect) | None => {
                let f = self.expr(callee);
                let vs: Vec<ValueId> = args.iter().map(|a| self.expr(a)).collect();
                self.emit(Op::CallInd(f, vs), t)
            }
        }
    }

    /// Pipeline fusion: `base|:f|?g|:h` (optionally reduced by `sum`/`prod`/`len`) becomes one
    /// loop — no intermediate arrays, element functions called directly (and then inlined).
    /// Returns None when a stage calls user functions: those stay on the `map` path, which the
    /// runtime may run in parallel.
    fn fused(&mut self, red: Option<Builtin>, chain: &Expr, t: &Type) -> Option<ValueId> {
        use ExprKind::*;
        let mut stages: Vec<(bool, InstId)> = Vec::new();
        let mut cur = chain;
        loop {
            match &cur.kind {
                MapPipe(xs, _) | FilterPipe(xs, _) => {
                    let lid = *self.inst.lambdas.get(&cur.id)?;
                    stages.push((matches!(cur.kind, MapPipe(..)) || self.inst.filter_as_map.contains(&cur.id), lid));
                    cur = xs;
                }
                _ => break,
            }
        }
        stages.reverse();
        let base = cur;
        // light stages only: no calls to user functions or closures
        for &(_, lid) in &stages {
            let li = &self.m.tp.insts[lid as usize];
            if li.calls.values().any(|c| matches!(c, CallTarget::Inst(_) | CallTarget::Indirect)) || !li.lambdas.is_empty() {
                return None;
            }
        }
        let (acc_t, init) = match red {
            Some(Builtin::Sum) | Some(Builtin::Prod) => {
                let one = matches!(red, Some(Builtin::Prod)) as i64;
                match t {
                    Type::Int => (Type::Int, Const::Int(one)),
                    Type::Float => (Type::Float, Const::Float(one as f64)),
                    _ => return None,
                }
            }
            Some(Builtin::Len) => (Type::Int, Const::Int(0)),
            None => (t.clone(), Const::Unit),
            Some(_) => return None,
        };
        // the element type entering the first stage
        let elem_t = {
            let li = &self.m.tp.insts[stages[0].1 as usize];
            li.vars[li.params[0] as usize].ty.clone()
        };
        // Only worth it when the kernel can become machine code: for strings, maps etc. the
        // interpreted loop is slower than the built-in `map` (measured on Benchmark B).
        let native = |t: &Type| match t {
            Type::Int | Type::Float | Type::Bool => true,
            Type::Array(e) => matches!(**e, Type::Int | Type::Float | Type::Bool),
            _ => false,
        };
        let stage_types_ok = stages.iter().all(|&(_, lid)| {
            let li = &self.m.tp.insts[lid as usize];
            native(&li.ret) && li.vars.iter().all(|v| native(&v.ty))
        });
        if !native(&elem_t) || !stage_types_ok || (red.is_none() && !native(&acc_t)) {
            return None;
        }
        let bt = self.ty(base);
        let (lo, hi, arr) = if let Range(a, b) = &base.kind {
            (self.bound(a), self.bound(b), None)
        } else if bt == Type::Range {
            let r = self.expr(base);
            (self.emit(Op::Un(UnK::RangeLo, r), Type::Int), self.emit(Op::Un(UnK::RangeHi, r), Type::Int), None)
        } else {
            let c = self.expr(base);
            let arr = if matches!(bt, Type::Array(_)) { c } else { self.emit(Op::Un(UnK::IterArr, c), Type::arr(elem_t.clone())) };
            let n = self.emit(Op::CallB(Builtin::Len, vec![arr]), Type::Int);
            (self.cint(0), n, Some(arr))
        };
        // closures capture by value at creation: read the captured values once, before the loop
        let calls: Vec<(bool, FuncId, Vec<ValueId>, Type)> = stages
            .iter()
            .map(|&(is_map, lid)| {
                let fid = self.m.func_for(lid);
                let caps = self.m.tp.insts[lid as usize].captures.clone();
                let vals: Vec<ValueId> = caps.iter().map(|&(pv, _)| self.read(pv)).collect();
                (is_map, fid, vals, self.m.tp.insts[lid as usize].ret.clone())
            })
            .collect();
        // The loop becomes its own function ("kernel"): it is compiled to machine code on its
        // own even when the surrounding function is not (e.g. a `main` that also prints maps).
        let has_arr = arr.is_some();
        let mut args = vec![lo, hi];
        args.extend(arr);
        let mut kparams: Vec<Type> = vec![Type::Int, Type::Int];
        if has_arr {
            kparams.push(Type::arr(elem_t.clone()));
        }
        for c in &calls {
            for &v in &c.2 {
                args.push(v);
                kparams.push(self.f.value_types[v as usize].clone());
            }
        }
        let name = format!("{}.fused{}", self.f.name, self.m.funcs.len());
        let kernel = {
            let f = Function {
                name,
                params: vec![],
                ret: acc_t.clone(),
                blocks: vec![],
                value_types: vec![],
                ncaptures: 0,
                pure: false,
                heavy: false,
                may_trap: true,
                uses_try: false,
                memo: false,
            };
            let mut k = FB {
                m: &mut *self.m,
                inst: self.inst,
                f,
                cur: 0,
                done: vec![],
                defs: HashMap::new(),
                incomplete: HashMap::new(),
                sealed: vec![],
                preds: vec![],
                synth: vec![],
                loops: vec![],
                try_depth: 0,
                phis: HashSet::new(),
                global_vals: HashMap::new(),
            };
            let entry = k.new_block();
            k.seal(entry);
            k.cur = entry;
            let ps: Vec<ValueId> = kparams
                .iter()
                .map(|t| {
                    let v = k.f.new_value(t.clone());
                    k.f.blocks[0].params.push(v);
                    k.f.params.push(v);
                    v
                })
                .collect();
            let (lo, hi) = (ps[0], ps[1]);
            let arr = if has_arr { Some(ps[2]) } else { None };
            let mut next = if has_arr { 3 } else { 2 };
            let calls: Vec<(bool, FuncId, Vec<ValueId>, Type)> = calls
                .into_iter()
                .map(|(m, fid, caps, rt)| {
                    let c: Vec<ValueId> = ps[next..next + caps.len()].to_vec();
                    next += caps.len();
                    (m, fid, c, rt)
                })
                .collect();
            let r = k.fused_loop(red, &acc_t, init, &elem_t, lo, hi, arr, calls);
            k.term(Term::Ret(r));
            k.finish()
        };
        let fid = self.m.funcs.len() as FuncId;
        self.m.funcs.push(Some(kernel));
        Some(self.emit(Op::Call(fid, args), acc_t))
    }

    #[allow(clippy::too_many_arguments)]
    fn fused_loop(&mut self, red: Option<Builtin>, acc_t: &Type, init: Const, elem_t: &Type, lo: ValueId, hi: ValueId, arr: Option<ValueId>, calls: Vec<(bool, FuncId, Vec<ValueId>, Type)>) -> ValueId {
        let acc_t = acc_t.clone();
        let elem_t = elem_t.clone();
        let acc = self.synth_var(acc_t.clone());
        let a0 = match init {
            Const::Unit => self.emit(Op::Array(vec![]), acc_t.clone()),
            c => self.emit(Op::Const(c), acc_t.clone()),
        };
        self.write_var(acc, a0);
        let ctr = self.synth_var(Type::Int);
        self.write_var(ctr, lo);
        let header = self.new_block();
        self.term(Term::Jump(header, vec![]));
        self.cur = header;
        let i = self.read(ctr);
        let cv = self.emit(Op::Bin(BinK::ICmp(Cmp::Lt), i, hi), Type::Bool);
        let bb = self.new_block();
        let exit = self.new_block();
        let latch = self.new_block();
        self.term(Term::Br(cv, bb, vec![], exit, vec![]));
        self.seal(bb);
        self.cur = bb;
        let mut x = match arr {
            Some(a) => self.emit(Op::Index(a, i), elem_t.clone()),
            None => i,
        };
        for (is_map, fid, caps, rt) in calls {
            let mut args = caps;
            args.push(x);
            let r = self.emit(Op::Call(fid, args), rt);
            if is_map {
                x = r;
            } else {
                let keep = self.new_block();
                self.term(Term::Br(r, keep, vec![], latch, vec![]));
                self.seal(keep);
                self.cur = keep;
            }
        }
        let a = self.read(acc);
        let a2 = match red {
            Some(Builtin::Sum) => self.binop(BinOp::Add, &acc_t, &acc_t, a, x),
            Some(Builtin::Prod) => self.binop(BinOp::Mul, &acc_t, &acc_t, a, x),
            Some(_) => {
                let one = self.cint(1);
                self.emit(Op::Bin(BinK::IAdd, a, one), Type::Int)
            }
            None => self.emit(Op::CallB(Builtin::Push, vec![a, x]), acc_t.clone()),
        };
        self.write_var(acc, a2);
        self.term(Term::Jump(latch, vec![]));
        self.seal(latch);
        self.cur = latch;
        let i2 = self.read(ctr);
        let one = self.cint(1);
        let n2 = self.emit(Op::Bin(BinK::IAdd, i2, one), Type::Int);
        self.write_var(ctr, n2);
        self.term(Term::Jump(header, vec![]));
        self.seal(header);
        self.seal(exit);
        self.cur = exit;
        self.read(acc)
    }

    fn builtin(&mut self, b: Builtin, args: &[&Expr], t: Type) -> ValueId {
        use Builtin as B;
        if matches!(b, B::Sum | B::Prod | B::Len) && args.len() == 1 && matches!(args[0].kind, ExprKind::MapPipe(..) | ExprKind::FilterPipe(..)) {
            if let Some(v) = self.fused(Some(b), args[0], &t) {
                return v;
            }
        }
        match b {
            B::Type => {
                let s = self.ty(args[0]).display(&self.m.tp.struct_names());
                let _ = self.expr(args[0]);
                return self.cstr(&s);
            }
            B::Str => {
                let v = self.expr(args[0]);
                if self.ty(args[0]) == Type::Str {
                    return v;
                }
                return self.emit(Op::Un(UnK::ToStr, v), Type::Str);
            }
            B::Float => {
                let v = self.expr(args[0]);
                match self.ty(args[0]) {
                    Type::Float => return v,
                    Type::Int => return self.emit(Op::Un(UnK::IToF, v), Type::Float),
                    _ => return self.emit(Op::CallB(b, vec![v]), Type::Float),
                }
            }
            B::Int => {
                let v = self.expr(args[0]);
                if self.ty(args[0]) == Type::Int {
                    return v;
                }
                return self.emit(Op::CallB(b, vec![v]), Type::Int);
            }
            B::Sqrt | B::Sin | B::Cos | B::Tan | B::Exp | B::Log | B::Floor | B::Ceil | B::Round => {
                let mut v = self.expr(args[0]);
                if self.ty(args[0]) == Type::Int {
                    v = self.emit(Op::Un(UnK::IToF, v), Type::Float);
                }
                return self.emit(Op::CallB(b, vec![v]), t);
            }
            _ => {}
        }
        let mut vs: Vec<ValueId> = args.iter().map(|a| self.expr(a)).collect();
        if b == B::Split && vs.len() == 1 {
            let ws = self.cstr(""); // split(s): on whitespace
            vs.push(ws);
        }
        self.emit(Op::CallB(b, vs), if t == Type::Never { Type::Unit } else { t })
    }
}

fn args_mut(t: &mut Term, k: usize) -> &mut Vec<ValueId> {
    match (t, k) {
        (Term::Jump(_, a), 0) => a,
        (Term::Br(_, _, a, _, _), 0) => a,
        (Term::Br(_, _, _, _, b), 1) => b,
        _ => panic!("terminator edge has no arguments"),
    }
}
