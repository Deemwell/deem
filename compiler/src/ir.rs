//! Deem IR ("AIR"): typed SSA, basic blocks with block parameters (instead of φ-nodes),
//! fully monomorphic. This is the project's own representation; backends
//! (interpreter, Cranelift JIT/AOT) consume it, the optimizer transforms it.

use crate::builtins::Builtin;
use crate::types::Type;
use std::fmt::Write;
use std::sync::Arc;

pub type ValueId = u32;
pub type BlockId = u32;
pub type FuncId = u32;
pub const NO_VALUE: ValueId = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Arc<str>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn text(self) -> &'static str {
        match self {
            Cmp::Eq => "eq",
            Cmp::Ne => "ne",
            Cmp::Lt => "lt",
            Cmp::Le => "le",
            Cmp::Gt => "gt",
            Cmp::Ge => "ge",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinK {
    IAdd,
    ISub,
    IMul,
    /// floor division, traps on 0
    IDiv,
    /// floor modulo, traps on 0
    IMod,
    IPow,
    /// arithmetic shift right (produced by strength reduction)
    IShr,
    IShl,
    IAnd,
    FAdd,
    FSub,
    FMul,
    FDiv,
    FMod,
    FPow,
    ICmp(Cmp),
    FCmp(Cmp),
    /// string comparison
    SCmp(Cmp),
    /// structural equality for any other type
    Eq,
    Ne,
    /// generic ordering (arrays: lexicographic)
    Ord(Cmp),
    SAdd,
    AAdd,
}

impl BinK {
    pub fn traps(self) -> bool {
        matches!(self, BinK::IDiv | BinK::IMod | BinK::IPow)
    }
    pub fn text(self) -> String {
        match self {
            BinK::ICmp(c) => format!("icmp.{}", c.text()),
            BinK::FCmp(c) => format!("fcmp.{}", c.text()),
            BinK::SCmp(c) => format!("scmp.{}", c.text()),
            BinK::Ord(c) => format!("ord.{}", c.text()),
            o => format!("{:?}", o).to_lowercase(),
        }
    }
    pub fn commutative(self) -> bool {
        matches!(self, BinK::IAdd | BinK::IMul | BinK::IAnd | BinK::FAdd | BinK::FMul | BinK::Eq | BinK::Ne | BinK::ICmp(Cmp::Eq) | BinK::ICmp(Cmp::Ne))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnK {
    INeg,
    FNeg,
    Not,
    IToF,
    ToStr,
    /// convert any iterable (array/str/map/any) into an array for `@x:coll` loops
    IterArr,
    RangeLo,
    RangeHi,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PathElem {
    Index(ValueId),
    Field(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Const(Const),
    /// value of an unreachable/uninitialised variable
    Undef,
    Bin(BinK, ValueId, ValueId),
    Un(UnK, ValueId),
    Call(FuncId, Vec<ValueId>),
    CallInd(ValueId, Vec<ValueId>),
    CallB(Builtin, Vec<ValueId>),
    Closure(FuncId, Vec<ValueId>),
    Array(Vec<ValueId>),
    MapLit(Vec<ValueId>),
    Struct(u32, Vec<ValueId>),
    Range(ValueId, ValueId),
    Index(ValueId, ValueId),
    Field(ValueId, u32),
    /// in-place nested update: returns the new root value
    SetPath(ValueId, Vec<PathElem>, ValueId),
    Concat(Vec<ValueId>),
    Global(u32),
    SetGlobal(u32, ValueId),
    /// independent pure calls executed in parallel (produced by the scheduler)
    ParCall(Vec<(FuncId, Vec<ValueId>)>, Vec<ValueId>),
    TryExit,
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub dst: ValueId,
    pub op: Op,
    /// bit k set ⇒ operand k (in `operands()` order) dies here and may be moved
    pub kill: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Jump(BlockId, Vec<ValueId>),
    Br(ValueId, BlockId, Vec<ValueId>, BlockId, Vec<ValueId>),
    Ret(ValueId),
    /// enter a `??` region: run `body`; on error jump to `handler`
    TryEnter(BlockId, BlockId),
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub params: Vec<ValueId>,
    pub insts: Vec<Inst>,
    pub term: Term,
    pub term_kill: u64,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub params: Vec<ValueId>,
    pub ret: Type,
    pub blocks: Vec<Block>,
    pub value_types: Vec<Type>,
    pub ncaptures: usize,
    /// computed by `opt::effects`
    pub pure: bool,
    pub heavy: bool,
    /// may raise a runtime error (computed by `opt::effects`)
    pub may_trap: bool,
    pub uses_try: bool,
    /// results are cached by the runtime (opt::memo)
    pub memo: bool,
}

#[derive(Clone, Debug)]
pub struct StructDesc {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

#[derive(Clone, Debug)]
pub struct Module {
    pub funcs: Vec<Function>,
    pub structs: Vec<StructDesc>,
    pub globals: Vec<(String, Type)>,
    pub entry: FuncId,
}

impl Inst {
    /// Values defined by this instruction (`parallel{..}` defines several).
    pub fn defs(&self) -> Vec<ValueId> {
        match &self.op {
            Op::ParCall(_, d) => d.clone(),
            _ if self.dst != NO_VALUE => vec![self.dst],
            _ => vec![],
        }
    }
}

impl Op {
    pub fn operands(&self) -> Vec<ValueId> {
        match self {
            Op::Const(_) | Op::Undef | Op::Global(_) | Op::TryExit => vec![],
            Op::Bin(_, a, b) | Op::Range(a, b) | Op::Index(a, b) => vec![*a, *b],
            Op::Un(_, a) | Op::Field(a, _) | Op::SetGlobal(_, a) => vec![*a],
            Op::Call(_, xs) | Op::CallB(_, xs) | Op::Closure(_, xs) | Op::Array(xs) | Op::MapLit(xs) | Op::Struct(_, xs) | Op::Concat(xs) => xs.clone(),
            Op::CallInd(f, xs) => {
                let mut v = vec![*f];
                v.extend(xs);
                v
            }
            Op::SetPath(r, p, v) => {
                let mut o = vec![*r];
                for e in p {
                    if let PathElem::Index(i) = e {
                        o.push(*i)
                    }
                }
                o.push(*v);
                o
            }
            Op::ParCall(calls, _) => calls.iter().flat_map(|c| c.1.iter().copied()).collect(),
        }
    }
    pub fn map_operands(&mut self, f: &mut dyn FnMut(ValueId) -> ValueId) {
        match self {
            Op::Const(_) | Op::Undef | Op::Global(_) | Op::TryExit => {}
            Op::Bin(_, a, b) | Op::Range(a, b) | Op::Index(a, b) => {
                *a = f(*a);
                *b = f(*b);
            }
            Op::Un(_, a) | Op::Field(a, _) | Op::SetGlobal(_, a) => *a = f(*a),
            Op::Call(_, xs) | Op::CallB(_, xs) | Op::Closure(_, xs) | Op::Array(xs) | Op::MapLit(xs) | Op::Struct(_, xs) | Op::Concat(xs) => {
                for x in xs.iter_mut() {
                    *x = f(*x)
                }
            }
            Op::CallInd(g, xs) => {
                *g = f(*g);
                for x in xs.iter_mut() {
                    *x = f(*x)
                }
            }
            Op::SetPath(r, p, v) => {
                *r = f(*r);
                for e in p.iter_mut() {
                    if let PathElem::Index(i) = e {
                        *i = f(*i)
                    }
                }
                *v = f(*v);
            }
            Op::ParCall(calls, _) => {
                for c in calls.iter_mut() {
                    for x in c.1.iter_mut() {
                        *x = f(*x)
                    }
                }
            }
        }
    }
}

impl Term {
    pub fn operands(&self) -> Vec<ValueId> {
        match self {
            Term::Jump(_, a) => a.clone(),
            Term::Br(c, _, a, _, b) => {
                let mut v = vec![*c];
                v.extend(a);
                v.extend(b);
                v
            }
            Term::Ret(v) => vec![*v],
            Term::TryEnter(..) | Term::Unreachable => vec![],
        }
    }
    pub fn map_operands(&mut self, f: &mut dyn FnMut(ValueId) -> ValueId) {
        match self {
            Term::Jump(_, a) => {
                for x in a.iter_mut() {
                    *x = f(*x)
                }
            }
            Term::Br(c, _, a, _, b) => {
                *c = f(*c);
                for x in a.iter_mut().chain(b.iter_mut()) {
                    *x = f(*x)
                }
            }
            Term::Ret(v) => *v = f(*v),
            _ => {}
        }
    }
    pub fn succs(&self) -> Vec<BlockId> {
        match self {
            Term::Jump(b, _) => vec![*b],
            Term::Br(_, a, _, b, _) => vec![*a, *b],
            Term::TryEnter(a, b) => vec![*a, *b],
            _ => vec![],
        }
    }
    /// Arguments passed to successor `s` (by position in `succs()`).
    pub fn args_for(&self, k: usize) -> &[ValueId] {
        match (self, k) {
            (Term::Jump(_, a), 0) => a,
            (Term::Br(_, _, a, _, _), 0) => a,
            (Term::Br(_, _, _, _, b), 1) => b,
            _ => &[],
        }
    }
    pub fn map_targets(&mut self, f: &mut dyn FnMut(BlockId) -> BlockId) {
        match self {
            Term::Jump(b, _) => *b = f(*b),
            Term::Br(_, a, _, b, _) => {
                *a = f(*a);
                *b = f(*b)
            }
            Term::TryEnter(a, b) => {
                *a = f(*a);
                *b = f(*b)
            }
            _ => {}
        }
    }
}

impl Function {
    pub fn new_value(&mut self, t: Type) -> ValueId {
        self.value_types.push(t);
        (self.value_types.len() - 1) as ValueId
    }
    pub fn preds(&self) -> Vec<Vec<BlockId>> {
        let mut p = vec![vec![]; self.blocks.len()];
        for (i, b) in self.blocks.iter().enumerate() {
            for s in b.term.succs() {
                p[s as usize].push(i as BlockId);
            }
        }
        p
    }
    pub fn inst_count(&self) -> usize {
        self.blocks.iter().map(|b| b.insts.len() + 1).sum()
    }
    /// Reverse post-order of reachable blocks.
    pub fn rpo(&self) -> Vec<BlockId> {
        let mut seen = vec![false; self.blocks.len()];
        let mut post = Vec::new();
        let mut stack: Vec<(BlockId, usize)> = vec![(0, 0)];
        seen[0] = true;
        while let Some((b, i)) = stack.pop() {
            let succs = self.blocks[b as usize].term.succs();
            if i < succs.len() {
                stack.push((b, i + 1));
                let s = succs[i];
                if !seen[s as usize] {
                    seen[s as usize] = true;
                    stack.push((s, 0));
                }
            } else {
                post.push(b);
            }
        }
        post.reverse();
        post
    }
}

// ---------------------------------------------------------------- printer
fn vname(v: ValueId) -> String {
    if v == NO_VALUE {
        "_".into()
    } else {
        format!("v{}", v)
    }
}
fn vlist(xs: &[ValueId]) -> String {
    xs.iter().map(|&x| vname(x)).collect::<Vec<_>>().join(", ")
}

impl Module {
    pub fn struct_names(&self) -> Vec<String> {
        self.structs.iter().map(|s| s.name.clone()).collect()
    }
    pub fn fname(&self, f: FuncId) -> &str {
        &self.funcs[f as usize].name
    }
    pub fn print_op(&self, op: &Op) -> String {
        match op {
            Op::Const(c) => match c {
                Const::Unit => "const ()".into(),
                Const::Int(v) => format!("const {}", v),
                Const::Float(v) => format!("const {:?}", v),
                Const::Bool(v) => format!("const {}", v),
                Const::Str(s) => format!("const {:?}", &**s),
            },
            Op::Undef => "undef".into(),
            Op::Bin(k, a, b) => format!("{} {}, {}", k.text(), vname(*a), vname(*b)),
            Op::Un(k, a) => format!("{} {}", format!("{:?}", k).to_lowercase(), vname(*a)),
            Op::Call(f, xs) => format!("call @{}({})", self.fname(*f), vlist(xs)),
            Op::CallInd(f, xs) => format!("call_indirect {}({})", vname(*f), vlist(xs)),
            Op::CallB(b, xs) => format!("builtin {}({})", b.name(), vlist(xs)),
            Op::Closure(f, xs) => format!("closure @{} [{}]", self.fname(*f), vlist(xs)),
            Op::Array(xs) => format!("array [{}]", vlist(xs)),
            Op::MapLit(xs) => format!("map [{}]", vlist(xs)),
            Op::Struct(s, xs) => format!("struct {}({})", self.structs[*s as usize].name, vlist(xs)),
            Op::Range(a, b) => format!("range {}..{}", vname(*a), vname(*b)),
            Op::Index(a, i) => format!("index {}[{}]", vname(*a), vname(*i)),
            Op::Field(a, i) => format!("field {}.{}", vname(*a), i),
            Op::SetPath(r, p, v) => format!(
                "setpath {}{} = {}",
                vname(*r),
                p.iter().map(|e| match e {
                    PathElem::Index(i) => format!("[{}]", vname(*i)),
                    PathElem::Field(f) => format!(".{}", f),
                }).collect::<String>(),
                vname(*v)
            ),
            Op::Concat(xs) => format!("concat {}", vlist(xs)),
            Op::Global(g) => format!("global ${}", self.globals[*g as usize].0),
            Op::SetGlobal(g, v) => format!("setglobal ${} = {}", self.globals[*g as usize].0, vname(*v)),
            Op::ParCall(calls, dsts) => format!(
                "parallel {{ {} }}",
                calls.iter().zip(dsts).map(|(c, d)| format!("{} = @{}({})", vname(*d), self.fname(c.0), vlist(&c.1))).collect::<Vec<_>>().join("; ")
            ),
            Op::TryExit => "try_exit".into(),
        }
    }

    pub fn print_func(&self, fi: FuncId) -> String {
        let f = &self.funcs[fi as usize];
        let sn = self.struct_names();
        let mut s = String::new();
        let ps: Vec<String> = f.params.iter().map(|&p| format!("{}: {}", vname(p), f.value_types[p as usize].display(&sn))).collect();
        let _ = writeln!(
            s,
            "fn @{}({}) -> {}  ; {}{}{}",
            f.name,
            ps.join(", "),
            f.ret.display(&sn),
            if f.pure { "pure" } else { "effectful" },
            if f.heavy { ", heavy" } else { "" },
            if f.ncaptures > 0 { format!(", captures={}", f.ncaptures) } else { String::new() }
        );
        if f.memo {
            let n = s.len() - 1;
            s.insert_str(n, ", memoized");
        }
        for (bi, b) in f.blocks.iter().enumerate() {
            let bp: Vec<String> = b.params.iter().map(|&p| format!("{}: {}", vname(p), f.value_types[p as usize].display(&sn))).collect();
            let _ = writeln!(s, "  b{}({}):", bi, bp.join(", "));
            for i in &b.insts {
                let mv = if i.kill != 0 { format!("   ; moves={:b}", i.kill) } else { String::new() };
                if i.dst == NO_VALUE {
                    let _ = writeln!(s, "    {}{}", self.print_op(&i.op), mv);
                } else {
                    let _ = writeln!(s, "    {}: {} = {}{}", vname(i.dst), f.value_types[i.dst as usize].display(&sn), self.print_op(&i.op), mv);
                }
            }
            let t = match &b.term {
                Term::Jump(t, a) => format!("jump b{}({})", t, vlist(a)),
                Term::Br(c, t, a, e, b2) => format!("br {}, b{}({}), b{}({})", vname(*c), t, vlist(a), e, vlist(b2)),
                Term::Ret(v) => format!("ret {}", vname(*v)),
                Term::TryEnter(a, h) => format!("try b{} catch b{}", a, h),
                Term::Unreachable => "unreachable".into(),
            };
            let _ = writeln!(s, "    {}", t);
        }
        s
    }

    pub fn print(&self) -> String {
        let mut s = String::new();
        for (i, st) in self.structs.iter().enumerate() {
            let _ = writeln!(s, "struct {} #{} {{ {} }}", st.name, i, st.fields.iter().map(|f| format!("{}: {}", f.0, f.1.display(&self.struct_names()))).collect::<Vec<_>>().join(", "));
        }
        for (i, g) in self.globals.iter().enumerate() {
            let _ = writeln!(s, "global ${} #{}: {}", g.0, i, g.1.display(&self.struct_names()));
        }
        for fi in 0..self.funcs.len() {
            s += &self.print_func(fi as FuncId);
            s.push('\n');
        }
        s
    }

    pub fn stats(&self) -> (usize, usize, usize) {
        let insts: usize = self.funcs.iter().map(|f| f.inst_count()).sum();
        let blocks: usize = self.funcs.iter().map(|f| f.blocks.len()).sum();
        (self.funcs.len(), blocks, insts)
    }
}
