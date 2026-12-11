//! Native backends built on Cranelift (code generation only — loading and
//! linking are done by Deem itself).
//!
//! * **JIT**: eligible functions are compiled to machine code, laid out in
//!   executable memory by our own loader (relocations patched here), and
//!   called by the interpreter through uniform trampolines.
//! * **AOT**: the same code generator emits an object file which is linked
//!   with a small native runtime stub into a standalone executable.
//!
//! Eligible subset (v0.1, comparable to Numba's "nopython" mode): functions
//! whose values are all `int`/`float`/`bool`/`unit`, with arithmetic,
//! comparisons, branches, loops, direct calls, recursion, math builtins,
//! random numbers and `print`. Everything else stays in the interpreter.

mod hof;
mod loader;
mod rustgen;

use deem_compiler::builtins::Builtin;
use deem_compiler::ir::{self, BinK, Cmp, Const, Op, Term, UnK, NO_VALUE};
use deem_compiler::types::Type;
use deem_runtime::NativeEntry;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{types, AbiParam, BlockArg, ExtFuncData, ExternalName, FuncRef, InstBuilder, MemFlagsData, Signature, UserExternalName, UserFuncName, Value};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_codegen::isa::{CallConv, OwnedTargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::Context;
use cranelift_codegen::entity::EntityRef;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{default_libcall_names, FuncId, Linkage, Module};
use std::collections::{HashMap, HashSet};

pub struct Jit {
    pub entries: Vec<Option<NativeEntry>>,
    pub compiled: usize,
    pub code_bytes: usize,
    _mem: Option<loader::ExecMem>,
}

unsafe impl Send for Jit {}

fn scalar(t: &Type) -> bool {
    matches!(t, Type::Int | Type::Float | Type::Bool | Type::Unit)
}

thread_local! {
    /// AOT back ends (object file + stub, Rust source) only know flat arrays; the JIT also
    /// handles `[[int]]` / `[[float]]` and `main`'s top-level constants.
    static AOT_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn aot_mode() -> bool {
    AOT_MODE.with(|c| c.get())
}

struct AotGuard(bool);

impl AotGuard {
    fn new() -> AotGuard {
        AotGuard(AOT_MODE.with(|c| c.replace(true)))
    }
}

impl Drop for AotGuard {
    fn drop(&mut self) {
        AOT_MODE.with(|c| c.set(self.0));
    }
}

/// Arrays of arrays of scalars: 'I' = `[[int]]`, 'F' = `[[float]]` (raw `Arc<Vec<Value>>`, helpers only).
fn nested_kind(t: &Type) -> Option<char> {
    match t {
        Type::Array(e) => match &**e {
            Type::Array(x) if **x == Type::Int => Some('I'),
            Type::Array(x) if **x == Type::Float => Some('F'),
            _ => None,
        },
        _ => None,
    }
}

/// `[int]` -> 'i', `[float]` -> 'f': arrays that native code handles (as owned `Arc<Vec<_>>` pointers).
fn native_arr(t: &Type) -> Option<char> {
    if !aot_mode() {
        if let Some(k) = nested_kind(t) {
            return Some(k);
        }
    }
    match t {
        Type::Array(e) if **e == Type::Int => Some('i'),
        Type::Array(e) if **e == Type::Float => Some('f'),
        // [bool] is a Vec<u8> of 0/1 inside native code
        Type::Array(e) if **e == Type::Bool => Some('b'),
        _ => None,
    }
}

/// flat array kinds (`i`, `f`, `b`) have inline element access; nested ones go through helpers
fn flat(k: char) -> bool {
    k.is_ascii_lowercase()
}

fn ty_ok(t: &Type) -> bool {
    scalar(t) || native_arr(t).is_some()
}

fn op_supported(f: &ir::Function, inst: &ir::Inst) -> bool {
    let ty = |v: ir::ValueId| &f.value_types[v as usize];
    let arr = |v: ir::ValueId| native_arr(ty(v)).is_some();
    let op = &inst.op;
    match op {
        Op::Const(c) => !matches!(c, Const::Str(_)),
        Op::Undef | Op::Call(..) | Op::ParCall(..) => true,
        // scalar top-level constants are read from the interpreter (JIT; `main` assigns them)
        Op::Global(_) => matches!(ty(inst.dst), Type::Int | Type::Float | Type::Bool),
        Op::Bin(BinK::AAdd, a, b) => arr(*a) && ty(*a) == ty(*b),
        Op::Bin(k, a, b) => scalar(ty(*a)) && scalar(ty(*b)) && !matches!(k, BinK::SAdd | BinK::AAdd | BinK::SCmp(_) | BinK::Ord(_)),
        Op::Un(k, _) => matches!(k, UnK::INeg | UnK::FNeg | UnK::Not | UnK::IToF),
        Op::Index(a, i) => arr(*a) && *ty(*i) == Type::Int,
        Op::SetGlobal(_, v) => !aot_mode() && matches!(ty(*v), Type::Int | Type::Float | Type::Bool),
        Op::SetPath(r, path, v) => {
            let idx = |e: &ir::PathElem| matches!(e, ir::PathElem::Index(i) if *ty(*i) == Type::Int);
            arr(*r) && ((path.len() == 1 && idx(&path[0])) || (path.len() == 2 && nested_kind(ty(*r)).is_some() && idx(&path[0]) && idx(&path[1]) && scalar(ty(*v))))
        }
        Op::Array(xs) => native_arr(ty(inst.dst)).is_some() && xs.iter().all(|&x| scalar(ty(x))),
        Op::CallB(b, args) => match b {
            Builtin::Len | Builtin::Push => args.first().map(|&a| arr(a)).unwrap_or(false),
            Builtin::Sum | Builtin::Sort => args.first().map(|&a| arr(a) && nested_kind(ty(a)).is_none()).unwrap_or(false),
            Builtin::Fill => native_arr(ty(inst.dst)).is_some(),
            Builtin::Print => args.iter().all(|&a| ty_ok(ty(a))),
            _ if args.iter().any(|&a| !scalar(ty(a))) => false,
            Builtin::Min | Builtin::Max => args.len() == 2,
            _ => matches!(
                b,
                Builtin::Print
                    | Builtin::Sqrt
                    | Builtin::Sin
                    | Builtin::Cos
                    | Builtin::Tan
                    | Builtin::Exp
                    | Builtin::Log
                    | Builtin::Floor
                    | Builtin::Ceil
                    | Builtin::Round
                    | Builtin::Abs
                    | Builtin::Int
                    | Builtin::Float
                    | Builtin::Rand
                    | Builtin::Randint
                    | Builtin::Seed
            ),
        },
        _ => false,
    }
}

/// Human-readable reason why function `fi` is not compiled natively (None = it is).
pub fn why_not_native(m: &ir::Module, fi: usize) -> Option<String> {
    let ok = eligible(m);
    if ok[fi] {
        return None;
    }
    let f = &m.funcs[fi];
    let sn = m.struct_names();
    if f.ncaptures > 0 {
        return Some("is a closure with captured variables".into());
    }
    if f.uses_try {
        return Some("uses `??` (error regions run in the interpreter)".into());
    }
    if let Some(t) = f.value_types.iter().find(|t| !ty_ok(t)) {
        return Some(format!("uses a value of type {} (native code supports int/float/bool and [int]/[float])", t.display(&sn)));
    }
    for b in &f.blocks {
        for i in &b.insts {
            if !op_supported(f, i) {
                return Some(format!("uses `{}`", m.print_op(&i.op).split_whitespace().take(2).collect::<Vec<_>>().join(" ")));
            }
            if let Op::Call(c, _) = &i.op {
                if !ok[*c as usize] {
                    return Some(format!("calls non-native function @{}", m.funcs[*c as usize].name));
                }
            }
        }
    }
    Some("not eligible".into())
}

/// Which IR functions can be compiled natively (greatest fixpoint over calls).
pub fn eligible(m: &ir::Module) -> Vec<bool> {
    match (!aot_mode()).then(|| hof::lower(m)).flatten() {
        Some(l) => eligible_in(&l),
        None => eligible_in(m),
    }
}

fn eligible_in(m: &ir::Module) -> Vec<bool> {
    let mut ok: Vec<bool> = m
        .funcs
        .iter()
        .map(|f| {
            f.ncaptures == 0
                && !f.uses_try
                && f.params.len() <= 16
                && f.value_types.iter().all(ty_ok)
                && ty_ok(&f.ret)
                && f.blocks.iter().all(|b| b.insts.iter().all(|i| op_supported(f, i)) && !matches!(b.term, Term::TryEnter(..)))
        })
        .collect();
    loop {
        let mut changed = false;
        for (fi, f) in m.funcs.iter().enumerate() {
            if !ok[fi] {
                continue;
            }
            let callees_ok = f.blocks.iter().flat_map(|b| b.insts.iter()).all(|i| match &i.op {
                Op::Call(c, _) => ok[*c as usize],
                Op::ParCall(cs, _) => cs.iter().all(|c| ok[c.0 as usize]),
                _ => true,
            });
            if !callees_ok {
                ok[fi] = false;
                changed = true;
            }
        }
        if !changed {
            return ok;
        }
    }
}

fn cl_ty(t: &Type) -> types::Type {
    match t {
        Type::Float => types::F64,
        Type::Bool => types::I8,
        _ => types::I64,
    }
}

const HELPERS: &[(&str, &[types::Type], &[types::Type])] = &[
    ("deem_print", &[types::I64, types::I64, types::I64], &[]),
    ("deem_ipow", &[types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_fmod", &[types::F64, types::F64, types::I64], &[types::F64]),
    ("deem_fpow", &[types::F64, types::F64], &[types::F64]),
    ("deem_sin", &[types::F64], &[types::F64]),
    ("deem_cos", &[types::F64], &[types::F64]),
    ("deem_tan", &[types::F64], &[types::F64]),
    ("deem_exp", &[types::F64], &[types::F64]),
    ("deem_log", &[types::F64, types::I64], &[types::F64]),
    ("deem_f2i", &[types::F64, types::I64], &[types::I64]),
    ("deem_round", &[types::F64], &[types::I64]),
    ("deem_rand_f", &[], &[types::F64]),
    ("deem_randint_i", &[types::I64, types::I64], &[types::I64]),
    ("deem_seed_i", &[types::I64], &[]),
    ("deem_memo_get", &[types::I64, types::I64, types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_global_get", &[types::I64, types::I64], &[types::I64]),
    ("deem_memo_put", &[types::I64, types::I64, types::I64, types::I64, types::I64, types::I64], &[]),
    ("deem_arri_new", &[types::I64, types::I64], &[types::I64]),
    ("deem_arri_len", &[types::I64], &[types::I64]),
    ("deem_arri_get", &[types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arri_set", &[types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arri_push", &[types::I64, types::I64], &[types::I64]),
    ("deem_arri_cat", &[types::I64, types::I64], &[types::I64]),
    ("deem_arri_sum", &[types::I64], &[types::I64]),
    ("deem_arri_sort", &[types::I64], &[types::I64]),
    ("deem_arri_clone", &[types::I64], &[types::I64]),
    ("deem_arri_drop", &[types::I64], &[]),
    ("deem_arri_print", &[types::I64, types::I64], &[]),
    ("deem_arrf_new", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrf_len", &[types::I64], &[types::I64]),
    ("deem_arrf_get", &[types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrf_set", &[types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrf_push", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrf_cat", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrf_sum", &[types::I64], &[types::I64]),
    ("deem_arrf_sort", &[types::I64], &[types::I64]),
    ("deem_arrf_clone", &[types::I64], &[types::I64]),
    ("deem_arrf_drop", &[types::I64], &[]),
    ("deem_arrf_print", &[types::I64, types::I64], &[]),
    ("deem_arrb_new", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrb_len", &[types::I64], &[types::I64]),
    ("deem_arrb_get", &[types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrb_set", &[types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrb_push", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrb_cat", &[types::I64, types::I64], &[types::I64]),
    ("deem_arrb_sum", &[types::I64], &[types::I64]),
    ("deem_arrb_sort", &[types::I64], &[types::I64]),
    ("deem_arrb_clone", &[types::I64], &[types::I64]),
    ("deem_arrb_drop", &[types::I64], &[]),
    ("deem_arrb_print", &[types::I64, types::I64], &[]),
    ("deem_arri_sum_checked", &[types::I64, types::I64], &[types::I64]),
    ("deem_global_set", &[types::I64, types::I64, types::I64], &[]),
    ("deem_arrI_set2", &[types::I64, types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrF_set2", &[types::I64, types::I64, types::I64, types::I64, types::I64], &[types::I64]),
    ("deem_arrI_print", &[types::I64, types::I64], &[]),
    ("deem_arrF_print", &[types::I64, types::I64], &[]),
    ("deem_arrI_new", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrI_len", &[types::I64], &[types::I64]),
    ("deem_arrI_get", &[types::I64,types::I64,types::I64], &[types::I64]),
    ("deem_arrI_set", &[types::I64,types::I64,types::I64,types::I64], &[types::I64]),
    ("deem_arrI_push", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrI_cat", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrI_clone", &[types::I64], &[types::I64]),
    ("deem_arrI_drop", &[types::I64], &[]),
    ("deem_arrF_new", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrF_len", &[types::I64], &[types::I64]),
    ("deem_arrF_get", &[types::I64,types::I64,types::I64], &[types::I64]),
    ("deem_arrF_set", &[types::I64,types::I64,types::I64,types::I64], &[types::I64]),
    ("deem_arrF_push", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrF_cat", &[types::I64,types::I64], &[types::I64]),
    ("deem_arrF_clone", &[types::I64], &[types::I64]),
    ("deem_arrF_drop", &[types::I64], &[]),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Target {
    Ir(usize),
    Tramp(usize),
    Helper(usize),
}

/// How generated code refers to other functions (object-file symbols or our own JIT loader).
trait Refs {
    /// Byte offsets (data pointer, length) inside the runtime's `Vec<i64>`, when element
    /// access may be emitted inline (JIT: same process, layout checked at start-up).
    fn arr_layout(&self) -> Option<(i32, i32)> {
        None
    }
    fn call_conv(&self) -> CallConv;
    fn frontend_config(&self) -> TargetFrontendConfig;
    fn func_ref(&mut self, t: Target, sig: Signature, b: &mut FunctionBuilder) -> FuncRef;
}

struct ObjRefs {
    module: cranelift_object::ObjectModule,
    ids: HashMap<Target, FuncId>,
}

impl Refs for ObjRefs {
    fn call_conv(&self) -> CallConv {
        self.module.isa().default_call_conv()
    }
    fn frontend_config(&self) -> TargetFrontendConfig {
        self.module.isa().frontend_config()
    }
    fn func_ref(&mut self, t: Target, _sig: Signature, b: &mut FunctionBuilder) -> FuncRef {
        self.module.declare_func_in_func(self.ids[&t], b.func)
    }
}

struct JitRefs {
    cc: CallConv,
    fc: TargetFrontendConfig,
}

pub fn target_index(t: Target) -> (u32, u32) {
    match t {
        Target::Ir(i) => (0, i as u32),
        Target::Tramp(i) => (1, i as u32),
        Target::Helper(i) => (2, i as u32),
    }
}

impl Refs for JitRefs {
    fn arr_layout(&self) -> Option<(i32, i32)> {
        *ARR_LAYOUT
    }
    fn call_conv(&self) -> CallConv {
        self.cc
    }
    fn frontend_config(&self) -> TargetFrontendConfig {
        self.fc
    }
    fn func_ref(&mut self, t: Target, sig: Signature, b: &mut FunctionBuilder) -> FuncRef {
        let (ns, idx) = target_index(t);
        let name = b.func.declare_imported_user_function(UserExternalName::new(ns, idx));
        let sr = b.import_signature(sig);
        b.import_function(ExtFuncData { name: ExternalName::User(name), signature: sr, colocated: false, patchable: false })
    }
}

fn ir_sig(cc: CallConv, f: &ir::Function) -> Signature {
    let mut s = Signature::new(cc);
    for &p in &f.params {
        s.params.push(AbiParam::new(cl_ty(&f.value_types[p as usize])));
    }
    s.params.push(AbiParam::new(types::I64)); // error flag pointer
    s.returns.push(AbiParam::new(cl_ty(&f.ret)));
    s
}

fn helper_sig(cc: CallConv, i: usize) -> Signature {
    let mut s = Signature::new(cc);
    s.params.extend(HELPERS[i].1.iter().map(|t| AbiParam::new(*t)));
    s.returns.extend(HELPERS[i].2.iter().map(|t| AbiParam::new(*t)));
    s
}

fn tramp_sig(cc: CallConv) -> Signature {
    let mut s = Signature::new(cc);
    s.params.push(AbiParam::new(types::I64));
    s.params.push(AbiParam::new(types::I64));
    s.returns.push(AbiParam::new(types::I64));
    s
}

/// Layout of `Arc<Vec<i64>>` as produced by `Arc::into_raw` in this process, verified by
/// probing: (offset of the data pointer, offset of the length) in the `Vec`, and the
/// `ArcInner` counters at -16 (strong) / -8 (weak). None disables inline access.
static ARR_LAYOUT: std::sync::LazyLock<Option<(i32, i32)>> = std::sync::LazyLock::new(|| {
    use std::sync::Arc;
    if std::mem::size_of::<Vec<i64>>() != 24 {
        return None;
    }
    let mut v: Vec<i64> = Vec::with_capacity(7);
    v.extend([11, 22, 33]);
    let data = v.as_ptr() as usize;
    let a = Arc::new(v);
    let raw = Arc::into_raw(a.clone()) as *const usize;
    // SAFETY: `raw` points at a live Vec<i64> (24 bytes) inside an ArcInner; we only read.
    let words = unsafe { [*raw, *raw.add(1), *raw.add(2)] };
    let (strong, weak) = unsafe { (*raw.sub(2), *raw.sub(1)) };
    let pi = words.iter().position(|&w| w == data)?;
    let li = words.iter().position(|&w| w == 3)?;
    // the remaining word is the capacity (inline `push` checks len < cap)
    let ok = strong == 2 && weak == 1 && pi != li && words[3 - pi - li] == 7;
    // SAFETY: reclaim the reference created by into_raw.
    unsafe { drop(Arc::from_raw(raw as *const Vec<i64>)) };
    drop(a);
    ok.then_some(((pi * 8) as i32, (li * 8) as i32))
});

fn trusted(_b: &mut FunctionBuilder) -> MemFlagsData {
    MemFlagsData::trusted()
}

fn plain(_b: &mut FunctionBuilder) -> MemFlagsData {
    MemFlagsData::new()
}

fn bargs(vs: &[Value]) -> Vec<BlockArg> {
    vs.iter().map(|&v| BlockArg::from(v)).collect()
}

struct Gen<'a, 'b> {
    b: FunctionBuilder<'b>,
    refs: &'a mut dyn Refs,
    m: &'a ir::Module,
    f: &'a ir::Function,
    vals: Vec<Option<Value>>,
    errp: Value,
    trap_blocks: HashMap<u32, cranelift_codegen::ir::Block>,
    ret_ty: types::Type,
    fref_cache: HashMap<Target, FuncRef>,
    /// memo key (fid + up to 4 i64 args) when the function is memoized
    memo_key: Option<Vec<Value>>,
    /// array liveness (only array-typed values)
    live_in: Vec<HashSet<ir::ValueId>>,
    live_out: Vec<HashSet<ir::ValueId>>,
    /// array values whose reference was handed over by the current instruction
    transferred: HashSet<ir::ValueId>,
    /// array values still live after the current instruction
    after: HashSet<ir::ValueId>,
    /// integer constants of the function (division by a constant avoids the divide instruction)
    iconsts: HashMap<ir::ValueId, i64>,
    /// overflow flags of the current block not checked yet (one branch per block instead of one per operation)
    pending_of: Option<Value>,
    /// sign bits of add/sub overflow tests of the current block, OR-ed (checked with the flags)
    pending_sign: Option<Value>,
    /// per block: values known to be smaller than some int there (`x < y` decided the branch into it),
    /// so `x + 1` cannot overflow
    below: Vec<HashSet<ir::ValueId>>,
    /// the IR block being generated
    cur: usize,
    /// proven facts for bounds-check elimination: non-negative ints, constant array lengths,
    /// per-block inclusive upper bounds
    nonneg: HashSet<ir::ValueId>,
    alen: HashMap<ir::ValueId, i64>,
    ubound: Vec<HashMap<ir::ValueId, i64>>,
    /// per IR block: array pointer facts that stay true while the array value lives
    /// (an array value never changes length or buffer while it is live: sharing forces a copy)
    /// -> loaded `data` pointer
    data_cache: HashMap<ir::ValueId, Value>,
    /// (array value, index value) -> index after the bounds check (negative index wrapped)
    idx_cache: HashMap<(ir::ValueId, ir::ValueId), Value>,
    /// array value -> loaded length
    len_cache: HashMap<ir::ValueId, Value>,
    /// proven value ranges of int values: arithmetic on them needs no overflow check
    ranges: HashMap<ir::ValueId, (i128, i128)>,
    /// array values that are the only reference to their buffer wherever they are used
    /// (results of `SetPath` and tracked block parameters): writes need no ownership test
    uniq: HashSet<ir::ValueId>,
    /// block parameters that carry (length, data pointer) as two extra block parameters
    tracked: HashSet<ir::ValueId>,
    /// (length, data pointer) of array values whose descriptor is passed along instead of reloaded
    desc: HashMap<ir::ValueId, (Value, Value)>,
    /// array values whose length / data pointer are loaded right after their definition
    /// (used in a deeper loop than the one that defines them)
    prefetch: HashSet<ir::ValueId>,
    /// dominator tree parents and the cache state at the end of each finished IR block
    idom: Vec<Option<u32>>,
    cache_end: Vec<Option<CacheState>>,
    /// loops versioned on array lengths (see `plan_splits`)
    splits: Vec<Split>,
    /// while generating the unchecked copy of a split loop: its counter and the arrays whose length
    /// covers every value the counter takes there (`a[counter]` needs no bounds check)
    fast: Option<(ir::ValueId, HashSet<ir::ValueId>)>,
    preds: Vec<Vec<u32>>,
}

/// Where the length of a root array of a split loop comes from.
#[derive(Clone)]
enum LenSrc {
    /// defined outside the loop
    Value(ir::ValueId),
    /// the k-th parameter of the loop header (carried through the loop)
    Param(usize),
}

/// A loop `@j: j < n { ... a[j] ... }` generated twice: first an unchecked copy that runs while
/// `j < min(n, len(a), ...)`, then (entered from the unchecked copy's exit) the ordinary checked loop
/// with the current state, which finishes the iterations or raises the same error at the same moment.
struct Split {
    pre: u32,
    header: u32,
    /// loop blocks in reverse post order
    blocks: Vec<u32>,
    counter: ir::ValueId,
    bound: ir::ValueId,
    arrs: HashSet<ir::ValueId>,
    lens: Vec<LenSrc>,
    cblocks: HashMap<u32, cranelift_codegen::ir::Block>,
    lim: Option<Value>,
}

#[derive(Clone, Default)]
struct CacheState {
    data: HashMap<ir::ValueId, Value>,
    idx: HashMap<(ir::ValueId, ir::ValueId), Value>,
    len: HashMap<ir::ValueId, Value>,
}

/// Array values that are provably the only reference to their buffer at every use, and the
/// block parameters among them that are written (`tracked`: their incoming edges make the array
/// unique once, before the loop, and carry its length and data pointer).
///
/// A value is *clean* when it is only read (`a[i]`, `len`), written by `SetPath` as its last use,
/// passed on a CFG edge as its last use, or returned: it is never cloned, so its reference
/// count stays what it was at its definition. A `SetPath` result is unique when defined.
fn unique_arrays(f: &ir::Function, live_in: &[HashSet<ir::ValueId>], live_out: &[HashSet<ir::ValueId>]) -> (HashSet<ir::ValueId>, HashSet<ir::ValueId>) {
    let is_arr = |v: &ir::ValueId| native_arr(&f.value_types[*v as usize]).is_some_and(flat);
    let mut dirty: HashSet<ir::ValueId> = HashSet::new();
    let mut written: HashSet<ir::ValueId> = HashSet::new();
    let mut cands: HashSet<ir::ValueId> = HashSet::new();
    for (bi, blk) in f.blocks.iter().enumerate() {
        if bi != 0 {
            cands.extend(blk.params.iter().copied().filter(is_arr));
        }
        let mut live = live_out[bi].clone();
        for x in blk.term.operands().into_iter().filter(is_arr) {
            live.insert(x);
        }
        // edge arguments: a clone happens unless the value dies on the edge
        let edge_args = |args: &[ir::ValueId], to: u32, dirty: &mut HashSet<ir::ValueId>| {
            for (k, a) in args.iter().enumerate() {
                if is_arr(a) && (live_in[to as usize].contains(a) || args[k + 1..].contains(a)) {
                    dirty.insert(*a);
                }
            }
        };
        match &blk.term {
            Term::Jump(t, a) => edge_args(a, *t, &mut dirty),
            Term::Br(_, t, ta, e, ea) => {
                edge_args(ta, *t, &mut dirty);
                edge_args(ea, *e, &mut dirty);
            }
            Term::Ret(_) => {}
            _ => {}
        }
        for i in blk.insts.iter().rev() {
            match &i.op {
                Op::Index(..) => {}
                Op::CallB(Builtin::Len, _) => {}
                Op::SetPath(r, path, _) => {
                    if live.contains(r) {
                        dirty.insert(*r);
                    }
                    written.insert(*r);
                    if path.len() != 1 {
                        dirty.insert(*r);
                    }
                    if i.dst != NO_VALUE {
                        cands.insert(i.dst);
                    }
                }
                op => {
                    for x in op.operands() {
                        if is_arr(&x) {
                            dirty.insert(x);
                        }
                    }
                }
            }
            for d in i.defs() {
                live.remove(&d);
            }
            live.extend(i.op.operands().into_iter().filter(is_arr));
        }
    }
    let uniq: HashSet<ir::ValueId> = cands.into_iter().filter(|v| !dirty.contains(v)).collect();
    // block parameters are unique only if an edge makes them so: track those that are written
    let mut tracked = HashSet::new();
    let mut params = HashSet::new();
    for (bi, blk) in f.blocks.iter().enumerate() {
        if bi != 0 {
            params.extend(blk.params.iter().copied());
        }
    }
    let uniq: HashSet<ir::ValueId> = uniq.into_iter().filter(|v| !params.contains(v) || written.contains(v)).collect();
    for v in &uniq {
        if params.contains(v) {
            tracked.insert(*v);
        }
    }
    (uniq, tracked)
}

/// Ranges of int values that hold in every run (all int arithmetic is checked, so an operation
/// either computes its exact result or stops the program). A value is in the map only when its
/// range is proven: constants, `x & mask`, `x % c`, `x / c`, `int(bool)`, `len`, arithmetic on
/// proven ranges whose exact result fits in 64 bits, and block parameters whose every incoming
/// value is proven (iterated to a fixpoint; a parameter whose range keeps growing is dropped).
fn int_ranges(f: &ir::Function) -> HashMap<ir::ValueId, (i128, i128)> {
    const MIN: i128 = i64::MIN as i128;
    const MAX: i128 = i64::MAX as i128;
    let fits = |(a, b): (i128, i128)| a >= MIN && b <= MAX;
    let is_int = |v: ir::ValueId| f.value_types[v as usize] == Type::Int;
    let mut r: HashMap<ir::ValueId, (i128, i128)> = HashMap::new();
    let mut dropped: HashSet<ir::ValueId> = HashSet::new();
    let mut grows: HashMap<ir::ValueId, u32> = HashMap::new();
    let rpo = f.rpo();
    let preds = f.preds();
    let consts: HashMap<ir::ValueId, i64> = f.blocks.iter().flat_map(|b| b.insts.iter()).filter_map(|i| if let Op::Const(Const::Int(c)) = i.op { Some((i.dst, c)) } else { None }).collect();
    for _round in 0..20 {
        let mut changed = false;
        for &b in &rpo {
            let blk = &f.blocks[b as usize];
            // block parameters: the union of what every edge passes
            if b != 0 {
                for (k, &p) in blk.params.iter().enumerate() {
                    if !is_int(p) || dropped.contains(&p) {
                        continue;
                    }
                    let mut acc: Option<(i128, i128)> = None;
                    let mut known = true;
                    for &q in &preds[b as usize] {
                        let term = &f.blocks[q as usize].term;
                        let args: Vec<&[ir::ValueId]> = match term {
                            Term::Jump(t, a) if *t == b => vec![a.as_slice()],
                            Term::Br(_, t, ta, e, ea) => {
                                let mut v = vec![];
                                if *t == b {
                                    v.push(ta.as_slice());
                                }
                                if *e == b {
                                    v.push(ea.as_slice());
                                }
                                v
                            }
                            _ => vec![],
                        };
                        for a in args {
                            match a.get(k).and_then(|x| r.get(x)) {
                                Some(&(lo, hi)) => acc = Some(acc.map_or((lo, hi), |(x, y)| (x.min(lo), y.max(hi)))),
                                None => known = false,
                            }
                        }
                    }
                    let new = if known { acc } else { None };
                    match (new, r.get(&p).copied()) {
                        (Some(nv), old) if Some(nv) != old => {
                            let n = grows.entry(p).or_default();
                            *n += 1;
                            if *n > 6 {
                                dropped.insert(p);
                                r.remove(&p);
                            } else {
                                r.insert(p, nv);
                            }
                            changed = true;
                        }
                        (None, Some(_)) => {
                            r.remove(&p);
                            changed = true;
                        }
                        _ => {}
                    }
                }
            }
            for i in &blk.insts {
                if i.dst == NO_VALUE || !is_int(i.dst) {
                    continue;
                }
                let g = |v: &ir::ValueId| r.get(v).copied();
                let c = |v: &ir::ValueId| consts.get(v).copied().map(|x| x as i128);
                let nv: Option<(i128, i128)> = match &i.op {
                    Op::Const(Const::Int(x)) => Some((*x as i128, *x as i128)),
                    Op::Bin(BinK::IAnd, a, b) => match (c(b).or(c(a)), g(a), g(b)) {
                        (Some(m), _, _) if m >= 0 => Some((0, m)),
                        (_, Some((la, ha)), Some((lb, hb))) if la >= 0 && lb >= 0 => Some((0, ha.min(hb))),
                        _ => None,
                    },
                    Op::Bin(BinK::IMod, _, b) => c(b).filter(|m| *m > 0).map(|m| (0, m - 1)),
                    Op::Bin(BinK::IDiv, a, b) => match (g(a), c(b)) {
                        (Some((lo, hi)), Some(d)) if d > 0 => Some((lo.div_euclid(d), hi.div_euclid(d))),
                        _ => None,
                    },
                    Op::Bin(BinK::IShr, a, b) => match (g(a), c(b)) {
                        (Some((lo, hi)), Some(k)) if (0..63).contains(&k) => Some((lo >> k, hi >> k)),
                        _ => None,
                    },
                    Op::Bin(k @ (BinK::IAdd | BinK::ISub | BinK::IMul), a, b) => match (g(a), g(b)) {
                        (Some((la, ha)), Some((lb, hb))) => {
                            let v = match k {
                                BinK::IAdd => (la + lb, ha + hb),
                                BinK::ISub => (la - hb, ha - lb),
                                _ => {
                                    let ps = [la * lb, la * hb, ha * lb, ha * hb];
                                    (*ps.iter().min().unwrap(), *ps.iter().max().unwrap())
                                }
                            };
                            Some(v).filter(|v| fits(*v))
                        }
                        _ => None,
                    },
                    Op::CallB(Builtin::Int, a) if a.len() == 1 && f.value_types[a[0] as usize] == Type::Bool => Some((0, 1)),
                    Op::CallB(Builtin::Len, _) => Some((0, MAX)),
                    _ => None,
                };
                if nv != r.get(&i.dst).copied() {
                    match nv {
                        Some(v) => {
                            r.insert(i.dst, v);
                        }
                        None => {
                            r.remove(&i.dst);
                        }
                    }
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    r
}

/// For each block: values `x` such that the block is entered only through the true edge of
/// `br (x < y)` (y any int), and the blocks it alone leads into by a plain jump.
fn lt_facts(f: &ir::Function) -> Vec<HashSet<ir::ValueId>> {
    let n = f.blocks.len();
    let preds = f.preds();
    let mut out: Vec<HashSet<ir::ValueId>> = vec![HashSet::new(); n];
    for (p, blk) in f.blocks.iter().enumerate() {
        let Term::Br(c, t, _, e, _) = &blk.term else { continue };
        if t == e || preds[*t as usize].len() != 1 {
            continue;
        }
        let def = blk.insts.iter().find(|i| i.dst == *c);
        if let Some(ir::Inst { op: Op::Bin(BinK::ICmp(Cmp::Lt), x, _), .. }) = def {
            // the fact holds in the target and in a straight chain of single-predecessor blocks after it
            let mut cur = *t as usize;
            let _ = p;
            for _ in 0..n {
                out[cur].insert(*x);
                match &f.blocks[cur].term {
                    Term::Jump(nx, _) if preds[*nx as usize].len() == 1 => cur = *nx as usize,
                    _ => break,
                }
            }
        }
    }
    out
}

/// Argument lists that the edges into block `b` pass to its parameters.
fn incoming<'f>(f: &'f ir::Function, preds: &[Vec<u32>], b: u32) -> Vec<&'f [ir::ValueId]> {
    let mut out = vec![];
    for &q in &preds[b as usize] {
        match &f.blocks[q as usize].term {
            Term::Jump(t, a) if *t == b => out.push(a.as_slice()),
            Term::Br(_, t, ta, e, ea) => {
                if *t == b {
                    out.push(ta.as_slice());
                }
                if *e == b {
                    out.push(ea.as_slice());
                }
            }
            _ => {}
        }
    }
    out
}

/// Int values that are provably >= 0 (all int arithmetic is checked, so a sum or product of
/// non-negative values that did not trap is the exact non-negative result). Optimistic fixpoint
/// over block parameters (loop counters starting at a constant and counting up).
fn nonneg_values(f: &ir::Function) -> HashSet<ir::ValueId> {
    let preds = f.preds();
    let mut set: HashSet<ir::ValueId> = HashSet::new();
    // optimistic start: every int value defined by an instruction or block parameter
    for (bi, b) in f.blocks.iter().enumerate() {
        if bi != 0 {
            set.extend(b.params.iter().copied().filter(|p| f.value_types[*p as usize] == Type::Int));
        }
        set.extend(b.insts.iter().filter(|i| i.dst != NO_VALUE && f.value_types[i.dst as usize] == Type::Int).map(|i| i.dst));
    }
    let rpo = f.rpo();
    loop {
        let mut changed = false;
        for &bi in &rpo {
            let b = &f.blocks[bi as usize];
            if bi != 0 {
                for (k, &p) in b.params.iter().enumerate() {
                    if set.contains(&p) && !incoming(f, &preds, bi).iter().all(|a| a.get(k).is_some_and(|x| set.contains(x))) {
                        set.remove(&p);
                        changed = true;
                    }
                }
            }
            for i in &b.insts {
                if i.dst == NO_VALUE || f.value_types[i.dst as usize] != Type::Int {
                    continue;
                }
                let nn = match &i.op {
                    Op::Const(Const::Int(c)) => *c >= 0,
                    Op::Bin(BinK::IAdd | BinK::IMul, a, b2) => set.contains(a) && set.contains(b2),
                    Op::Bin(BinK::IAnd, a, b2) => set.contains(a) || set.contains(b2),
                    Op::CallB(Builtin::Len, _) => true,
                    _ => false,
                };
                if !nn && set.remove(&i.dst) {
                    changed = true;
                }
            }
        }
        if !changed {
            return set;
        }
    }
}

/// Constant lengths of flat arrays: `fill(c, _)`, writes keep the length, a block parameter has the
/// length that every incoming edge agrees on.
fn array_lengths(f: &ir::Function, consts: &HashMap<ir::ValueId, i64>) -> HashMap<ir::ValueId, i64> {
    #[derive(Clone, Copy, PartialEq)]
    enum L {
        Top,
        Known(i64),
        Bot,
    }
    let is_arr = |v: ir::ValueId| native_arr(&f.value_types[v as usize]).is_some_and(flat);
    let preds = f.preds();
    let rpo = f.rpo();
    let mut st: HashMap<ir::ValueId, L> = HashMap::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for &p in &b.params {
            if is_arr(p) {
                st.insert(p, if bi == 0 { L::Bot } else { L::Top });
            }
        }
        // defined later in reverse post-order than a loop header that reads them
        for i in &b.insts {
            if i.dst != NO_VALUE && is_arr(i.dst) {
                st.insert(i.dst, L::Top);
            }
        }
    }
    for &p in &f.params {
        if is_arr(p) {
            st.insert(p, L::Bot);
        }
    }
    let get = |st: &HashMap<ir::ValueId, L>, v: ir::ValueId| st.get(&v).copied().unwrap_or(L::Bot);
    for _ in 0..30 {
        let mut changed = false;
        for &bi in &rpo {
            let b = &f.blocks[bi as usize];
            if bi != 0 {
                for (k, &p) in b.params.iter().enumerate() {
                    if !is_arr(p) {
                        continue;
                    }
                    let mut acc = L::Top;
                    for a in incoming(f, &preds, bi) {
                        let x = a.get(k).map(|&x| get(&st, x)).unwrap_or(L::Bot);
                        acc = match (acc, x) {
                            (L::Top, y) => y,
                            (y, L::Top) => y,
                            (L::Known(a), L::Known(b2)) if a == b2 => L::Known(a),
                            _ => L::Bot,
                        };
                    }
                    if st.get(&p) != Some(&acc) {
                        st.insert(p, acc);
                        changed = true;
                    }
                }
            }
            for i in &b.insts {
                if i.dst == NO_VALUE || !is_arr(i.dst) {
                    continue;
                }
                let n = match &i.op {
                    Op::CallB(Builtin::Fill, a) => consts.get(&a[0]).map(|&c| L::Known(c.max(0))).unwrap_or(L::Bot),
                    Op::Array(xs) => L::Known(xs.len() as i64),
                    Op::SetPath(r, path, _) if path.len() == 1 => get(&st, *r),
                    _ => L::Bot,
                };
                if st.get(&i.dst) != Some(&n) {
                    st.insert(i.dst, n);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    // a parameter that never left Top (unreachable) is not a fact
    st.into_iter().filter_map(|(k, v)| if let L::Known(n) = v { Some((k, n)) } else { None }).collect()
}

/// Per block: inclusive upper bounds `x <= c` that hold on entry (the block, or a block that
/// dominates it, is entered only through the true edge of `br (x < c)` / `br (x <= c)`).
fn upper_bounds(f: &ir::Function, idom: &[Option<u32>], consts: &HashMap<ir::ValueId, i64>) -> Vec<HashMap<ir::ValueId, i64>> {
    let n = f.blocks.len();
    let preds = f.preds();
    let mut own: Vec<HashMap<ir::ValueId, i64>> = vec![HashMap::new(); n];
    for blk in f.blocks.iter() {
        let Term::Br(c, t, _, e, _) = &blk.term else { continue };
        if t == e || preds[*t as usize].len() != 1 {
            continue;
        }
        if let Some(ir::Inst { op: Op::Bin(BinK::ICmp(cmp @ (Cmp::Lt | Cmp::Le)), x, y), .. }) = blk.insts.iter().find(|i| i.dst == *c) {
            if let Some(&cv) = consts.get(y) {
                let ub = if *cmp == Cmp::Lt { cv.checked_sub(1) } else { Some(cv) };
                if let Some(ub) = ub {
                    own[*t as usize].entry(*x).and_modify(|o| *o = (*o).min(ub)).or_insert(ub);
                }
            }
        }
    }
    let mut out: Vec<HashMap<ir::ValueId, i64>> = vec![HashMap::new(); n];
    for b in f.rpo() {
        let mut m = match idom[b as usize] {
            Some(d) if d != b => out[d as usize].clone(),
            _ => HashMap::new(),
        };
        for (&x, &u) in &own[b as usize] {
            m.entry(x).and_modify(|o| *o = (*o).min(u)).or_insert(u);
        }
        out[b as usize] = m;
    }
    out
}

/// Magic multiplier and shift for signed 64-bit division by `d` (|d| >= 2), Hacker's Delight 10-1.
fn magic_s64(d: i64) -> (i64, u32) {
    let two63: u64 = 1 << 63;
    let ad = d.unsigned_abs();
    let t = two63 + ((d as u64) >> 63);
    let anc = t - 1 - t % ad;
    let mut p = 63u32;
    let mut q1 = two63 / anc;
    let mut r1 = two63 - q1 * anc;
    let mut q2 = two63 / ad;
    let mut r2 = two63 - q2 * ad;
    loop {
        p += 1;
        q1 = q1.wrapping_mul(2);
        r1 = r1.wrapping_mul(2);
        if r1 >= anc {
            q1 = q1.wrapping_add(1);
            r1 = r1.wrapping_sub(anc);
        }
        q2 = q2.wrapping_mul(2);
        r2 = r2.wrapping_mul(2);
        if r2 >= ad {
            q2 = q2.wrapping_add(1);
            r2 = r2.wrapping_sub(ad);
        }
        let delta = ad - r2;
        if !(q1 < delta || (q1 == delta && r1 == 0)) {
            break;
        }
    }
    let m = q2.wrapping_add(1) as i64;
    (if d < 0 { m.wrapping_neg() } else { m }, p - 64)
}

/// Backward liveness of array-typed values (reference ownership in native code).
pub(crate) fn arr_liveness(f: &ir::Function) -> (Vec<HashSet<ir::ValueId>>, Vec<HashSet<ir::ValueId>>) {
    let n = f.blocks.len();
    let is_arr = |v: &ir::ValueId| native_arr(&f.value_types[*v as usize]).is_some();
    let mut live_in = vec![HashSet::new(); n];
    let mut live_out = vec![HashSet::new(); n];
    let order: Vec<u32> = f.rpo().into_iter().rev().collect();
    loop {
        let mut changed = false;
        for &b in &order {
            let blk = &f.blocks[b as usize];
            let mut out: HashSet<ir::ValueId> = HashSet::new();
            for s in blk.term.succs() {
                out.extend(live_in[s as usize].iter().copied());
            }
            let mut live = out.clone();
            live.extend(blk.term.operands().into_iter().filter(is_arr));
            for i in blk.insts.iter().rev() {
                for d in i.defs() {
                    live.remove(&d);
                }
                live.extend(i.op.operands().into_iter().filter(is_arr));
            }
            for p in &blk.params {
                live.remove(p);
            }
            if out != live_out[b as usize] {
                live_out[b as usize] = out;
                changed = true;
            }
            if live != live_in[b as usize] {
                live_in[b as usize] = live;
                changed = true;
            }
        }
        if !changed {
            return (live_in, live_out);
        }
    }
}

impl<'a, 'b> Gen<'a, 'b> {
    fn v(&self, x: ir::ValueId) -> Value {
        self.vals[x as usize].expect("IR value used before definition in native codegen")
    }
    fn zero(&mut self, t: types::Type) -> Value {
        if t == types::F64 {
            self.b.ins().f64const(0.0)
        } else {
            self.b.ins().iconst(t, 0)
        }
    }
    fn fref(&mut self, t: Target) -> FuncRef {
        if let Some(r) = self.fref_cache.get(&t) {
            return *r;
        }
        let cc = self.refs.call_conv();
        let sig = match t {
            Target::Ir(i) => ir_sig(cc, &self.m.funcs[i]),
            Target::Helper(i) => helper_sig(cc, i),
            Target::Tramp(_) => tramp_sig(cc),
        };
        let r = self.refs.func_ref(t, sig, &mut self.b);
        self.fref_cache.insert(t, r);
        r
    }
    fn helper(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let i = HELPERS.iter().position(|h| h.0 == name).unwrap();
        let fr = self.fref(Target::Helper(i));
        let c = self.b.ins().call(fr, args);
        self.b.inst_results(c).first().copied()
    }
    /// Block that stores `code` into *err and returns (0).
    fn trap_block(&mut self, code: u32) -> cranelift_codegen::ir::Block {
        if let Some(b) = self.trap_blocks.get(&code) {
            return *b;
        }
        let cur = self.b.current_block().unwrap();
        let blk = self.b.create_block();
        self.b.set_cold_block(blk);
        self.b.switch_to_block(blk);
        if code != 0 {
            let c = self.b.ins().iconst(types::I32, code as i64);
            let mf = trusted(&mut self.b);
            self.b.ins().store(mf, c, self.errp, 0);
        }
        let z = self.zero(self.ret_ty);
        self.b.ins().return_(&[z]);
        self.b.switch_to_block(cur);
        self.trap_blocks.insert(code, blk);
        blk
    }
    /// Remember an overflow flag; `flush_overflow` checks all of them with one branch.
    fn note_overflow(&mut self, of: Value) {
        self.pending_of = Some(match self.pending_of {
            Some(p) => self.b.ins().bor(p, of),
            None => of,
        });
    }
    fn flush_overflow(&mut self) {
        if let Some(sg) = self.pending_sign.take() {
            let neg = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, sg, 0);
            self.note_overflow(neg);
        }
        if let Some(of) = self.pending_of.take() {
            self.trap_if(of, 8);
        }
    }
    /// Signed add/sub with an overflow test by sign bits: for r = x+y it overflowed iff
    /// (x^r)&(y^r) < 0; for r = x-y iff (x^y)&(x^r) < 0. Three ALU ops, no flags, one check per block.
    fn checked_addsub(&mut self, x: Value, y: Value, sub: bool) -> Value {
        let r = if sub { self.b.ins().isub(x, y) } else { self.b.ins().iadd(x, y) };
        let t = if sub {
            let a = self.b.ins().bxor(x, y);
            let c = self.b.ins().bxor(x, r);
            self.b.ins().band(a, c)
        } else {
            let a = self.b.ins().bxor(x, r);
            let c = self.b.ins().bxor(y, r);
            self.b.ins().band(a, c)
        };
        self.pending_sign = Some(match self.pending_sign {
            Some(p) => self.b.ins().bor(p, t),
            None => t,
        });
        r
    }
    fn trap_if(&mut self, cond: Value, code: u32) {
        let t = self.trap_block(code);
        let ok = self.b.create_block();
        self.b.ins().brif(cond, t, &[], ok, &[]);
        self.b.switch_to_block(ok);
    }
    fn check_err(&mut self) {
        let mf = trusted(&mut self.b);
        let e = self.b.ins().load(types::I32, mf, self.errp, 0);
        self.trap_if(e, 0);
    }
    fn call_ir(&mut self, callee: ir::FuncId, args: &[ir::ValueId]) -> Value {
        let fr = self.fref(Target::Ir(callee as usize));
        let mut a: Vec<Value> = args.iter().map(|&x| self.v(x)).collect();
        a.push(self.errp);
        let c = self.b.ins().call(fr, &a);
        let r = self.b.inst_results(c)[0];
        self.check_err();
        r
    }
    fn ty(&self, x: ir::ValueId) -> &Type {
        &self.f.value_types[x as usize]
    }

    /// Floor division / modulo by a constant `d >= 2`: multiply by the reciprocal instead of
    /// dividing (Hacker's Delight, signed magic numbers), then correct truncation to floor.
    fn int_div_const(&mut self, x: Value, d: i64, modulo: bool) -> Value {
        use types::I64;
        let (m, sh) = magic_s64(d);
        let mc = self.b.ins().iconst(I64, m);
        let mut q = self.b.ins().smulhi(x, mc);
        if m < 0 {
            q = self.b.ins().iadd(q, x);
        }
        if sh > 0 {
            let c = self.b.ins().iconst(I64, sh as i64);
            q = self.b.ins().sshr(q, c);
        }
        let c63 = self.b.ins().iconst(I64, 63);
        let sign = self.b.ins().ushr(q, c63);
        let q = self.b.ins().iadd(q, sign); // quotient rounded toward zero
        let dc = self.b.ins().iconst(I64, d);
        let qd = self.b.ins().imul(q, dc);
        let r = self.b.ins().isub(x, qd);
        // a negative remainder means the floor quotient is one less
        let neg = self.b.ins().ushr(r, c63);
        if modulo {
            let mask = self.b.ins().ineg(neg);
            let add = self.b.ins().band(mask, dc);
            self.b.ins().iadd(r, add)
        } else {
            self.b.ins().isub(q, neg)
        }
    }

    /// Floor division / modulo with Deem semantics (traps on 0, no overflow trap for MIN/-1).
    fn int_div(&mut self, x: Value, y: Value, modulo: bool) -> Value {
        let is0 = self.b.ins().icmp_imm_s(IntCC::Equal, y, 0);
        self.trap_if(is0, 1);
        let m1 = self.b.ins().icmp_imm_s(IntCC::Equal, y, -1);
        if !modulo {
            // i64::MIN / -1 = 2^63 does not fit
            let xmin = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
            let of = self.b.ins().band(m1, xmin);
            self.trap_if(of, 8);
        }
        let one = self.b.ins().iconst(types::I64, 1);
        let ys = self.b.ins().select(m1, one, y);
        let q0 = self.b.ins().sdiv(x, ys);
        let r0 = self.b.ins().srem(x, ys);
        let nx = self.b.ins().ineg(x);
        let zero = self.b.ins().iconst(types::I64, 0);
        let q = self.b.ins().select(m1, nx, q0);
        let r = self.b.ins().select(m1, zero, r0);
        let rnz = self.b.ins().icmp_imm_s(IntCC::NotEqual, r, 0);
        let x_ = self.b.ins().bxor(r, y);
        let diff = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, x_, 0);
        let adj = self.b.ins().band(rnz, diff);
        if modulo {
            let ry = self.b.ins().iadd(r, y);
            self.b.ins().select(adj, ry, r)
        } else {
            let qm = self.b.ins().iadd_imm_s(q, -1);
            self.b.ins().select(adj, qm, q)
        }
    }

    fn print_scalar(&mut self, x: ir::ValueId, last: bool) {
        let t = self.ty(x).clone();
        let v = self.v(x);
        let (kind, bits) = match t {
            Type::Int => (0, v),
            Type::Float => {
                let mf = plain(&mut self.b);
                (1, self.b.ins().bitcast(types::I64, mf, v))
            }
            Type::Bool => (2, self.b.ins().uextend(types::I64, v)),
            _ => (3, v),
        };
        let k = self.b.ins().iconst(types::I64, kind);
        let l = self.b.ins().iconst(types::I64, last as i64);
        self.helper("deem_print", &[k, bits, l]);
    }

    /// Proven inclusive upper bound of int value `x` in the current block (constants and loop-condition facts).
    fn ub_of(&self, x: ir::ValueId) -> Option<i64> {
        self.iconsts.get(&x).copied().or_else(|| self.ubound.get(self.cur).and_then(|m| m.get(&x)).copied())
    }
    fn ak(&self, x: ir::ValueId) -> Option<char> {
        native_arr(self.ty(x))
    }
    fn arr_helper(&mut self, k: char, op: &str, args: &[Value]) -> Option<Value> {
        self.helper(&format!("deem_arr{}_{}", k, op), args)
    }
    /// Address of element `i` of the array behind raw pointer `p` (inline access):
    /// negative indices count from the end; out of range traps with code 6 (R0101).
    fn elem_addr(&mut self, k: char, x: ir::ValueId, p: Value, i: Value, ix: ir::ValueId, (ptr_off, len_off): (i32, i32)) -> Value {
        use types::I64;
        // repeated access to the same element of the same array value in one block (`a[i] += x`):
        // the check is done once (all code here dominates the rest of the IR block)
        let proven = self.fast.as_ref().is_some_and(|(j, set)| *j == ix && set.contains(&x)) || self.alen.get(&x).is_some_and(|&l| {
            let c = self.iconsts.get(&ix).copied();
            let nonneg = self.nonneg.contains(&ix) || c.is_some_and(|c| c >= 0);
            nonneg && self.ub_of(ix).is_some_and(|u| u < l)
        });
        let idx = if proven {
            i
        } else if let Some(&idx) = self.idx_cache.get(&(x, ix)) {
            idx
        } else {
            let len = self.len_of(x, p, len_off);
            // fast path: 0 <= i < len is one unsigned compare; a negative index (counted from the
            // end) and a bad index go through a cold block
            let oob = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, i, len);
            let (slow, join) = (self.b.create_block(), self.b.create_block());
            let idx = self.b.append_block_param(join, I64);
            self.b.set_cold_block(slow);
            // in range: straight into `join` (no extra jump on the hot path)
            self.b.ins().brif(oob, slow, &[], join, &[BlockArg::from(i)]);
            self.b.switch_to_block(slow);
            let wrapped = self.b.ins().iadd(i, len);
            let nonneg = self.b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, i, 0);
            let bad = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, wrapped, len);
            let notok = self.b.ins().bor(bad, nonneg);
            let t = self.trap_block(6);
            self.b.ins().brif(notok, t, &[], join, &[BlockArg::from(wrapped)]);
            self.b.switch_to_block(join);
            self.idx_cache.insert((x, ix), idx);
            idx
        };
        let data = self.data_of(x, p, ptr_off);
        let off = if k == 'b' { idx } else { self.b.ins().ishl_imm_u(idx, 3) };
        self.b.ins().iadd(data, off)
    }
    /// If-conversion of `br c, T, E` where both sides are short chains of cheap scalar arithmetic that
    /// meet in one block M: compute the arithmetic speculatively (its overflow check is masked by the
    /// condition), pick the arguments of M with selects and jump to M. Removes data-dependent branches
    /// (`p[k] ? { c += 1 last = k }`). Returns false (emitting nothing) when the shape does not fit.
    fn try_ifconv(&mut self, b: u32, tb: &[cranelift_codegen::ir::Block], c: ir::ValueId, t: u32, ta: &[ir::ValueId], e: u32, ea: &[ir::ValueId]) -> bool {
        let f = self.f;
        // walk one side: (instructions, join block, arguments passed to it)
        let walk = |s: u32, args: &[ir::ValueId]| -> Option<(Vec<&ir::Inst>, u32, Vec<ir::ValueId>)> {
            let mut insts: Vec<&ir::Inst> = vec![];
            let (mut cur, mut a) = (s, args.to_vec());
            for _ in 0..4 {
                let blk = &f.blocks[cur as usize];
                if self.preds[cur as usize].len() != 1 || !blk.params.is_empty() || cur == b {
                    return Some((insts, cur, a));
                }
                insts.extend(blk.insts.iter());
                match &blk.term {
                    Term::Jump(n, na) => {
                        cur = *n;
                        a = na.clone();
                    }
                    _ => return None,
                }
            }
            None
        };
        if t == e {
            return false;
        }
        let (Some((ti, tm, targs)), Some((ei, em, eargs))) = (walk(t, ta), walk(e, ea)) else { return false };
        if tm != em || tm == b || targs.len() != eargs.len() || ti.len() + ei.len() > 3 {
            return false;
        }
        let cheap = |i: &&ir::Inst| {
            i.dst != NO_VALUE
                && matches!(&i.op, Op::Const(Const::Int(_)) | Op::Const(Const::Float(_)) | Op::Bin(BinK::IAdd | BinK::ISub | BinK::FAdd | BinK::FSub | BinK::FMul | BinK::IAnd | BinK::ICmp(_) | BinK::FCmp(_), ..))
                && scalar(&f.value_types[i.dst as usize])
        };
        if !ti.iter().all(cheap) || !ei.iter().all(cheap) {
            return false;
        }
        if targs.iter().chain(eargs.iter()).any(|&v| native_arr(&f.value_types[v as usize]).is_some()) || !f.blocks[tm as usize].params.iter().all(|&p| native_arr(&f.value_types[p as usize]).is_none()) {
            return false;
        }
        // arrays: nothing may die or be handed over on these edges
        let arrs = |s: &HashSet<ir::ValueId>| -> Vec<ir::ValueId> {
            let mut v: Vec<_> = s.iter().copied().filter(|x| native_arr(&f.value_types[*x as usize]).is_some()).collect();
            v.sort();
            v
        };
        let lo = arrs(&self.live_out[b as usize]);
        if arrs(&self.live_in[t as usize]) != lo || arrs(&self.live_in[e as usize]) != lo || arrs(&self.live_in[tm as usize]) != lo {
            return false;
        }
        let cv = self.v(c);
        self.after = HashSet::new();
        let mut run = |g: &mut Self, insts: &[&ir::Inst]| {
            for i in insts {
                g.inst(i);
            }
            let sg = g.pending_sign.take();
            let of = g.pending_of.take();
            (sg, of)
        };
        let (tsg, tof) = run(self, &ti);
        let (esg, eof) = run(self, &ei);
        // the overflow check of a side only counts when that side is taken
        let mut mask = |g: &mut Self, sg: Option<Value>, of: Option<Value>, take: bool| {
            let nc = if take { cv } else { g.b.ins().bxor_imm_u(cv, 1) };
            if let Some(sg) = sg {
                let z = g.zero(types::I64);
                let m = g.b.ins().select(nc, sg, z);
                g.pending_sign = Some(match g.pending_sign {
                    Some(p) => g.b.ins().bor(p, m),
                    None => m,
                });
            }
            if let Some(of) = of {
                let m = g.b.ins().band(of, nc);
                g.pending_of = Some(match g.pending_of {
                    Some(p) => g.b.ins().bor(p, m),
                    None => m,
                });
            }
        };
        mask(self, tsg, tof, true);
        mask(self, esg, eof, false);
        self.flush_overflow();
        let mut out = Vec::new();
        for (x, y) in targs.iter().zip(eargs.iter()) {
            let (tv, ev) = (self.v(*x), self.v(*y));
            out.push(if tv == ev { tv } else { self.b.ins().select(cv, tv, ev) });
        }
        self.b.ins().jump(tb[tm as usize], &bargs(&out));
        true
    }
    /// Length of array `x` (pointer `p`): from its descriptor or the per-dominator cache.
    fn len_of(&mut self, x: ir::ValueId, p: Value, len_off: i32) -> Value {
        if let Some(&l) = self.len_cache.get(&x) {
            return l;
        }
        let l = match self.desc.get(&x) {
            Some(&(l, _)) => l,
            None => {
                let mf = trusted(&mut self.b);
                self.b.ins().load(types::I64, mf, p, len_off)
            }
        };
        self.len_cache.insert(x, l);
        l
    }
    fn data_of(&mut self, x: ir::ValueId, p: Value, ptr_off: i32) -> Value {
        if let Some(&d) = self.data_cache.get(&x) {
            return d;
        }
        let d = match self.desc.get(&x) {
            Some(&(_, d)) => d,
            None => {
                let mf = trusted(&mut self.b);
                self.b.ins().load(types::I64, mf, p, ptr_off)
            }
        };
        self.data_cache.insert(x, d);
        d
    }
    /// Load length and data pointer of array value `x` now (so they dominate the loops that use it).
    fn preload(&mut self, x: ir::ValueId) {
        if let Some((ptr_off, len_off)) = self.refs.arr_layout() {
            let p = self.v(x);
            self.len_of(x, p, len_off);
            self.data_of(x, p, ptr_off);
        }
    }
    /// Array values that are read or written in a deeper loop than the one that defines them:
    /// their length / data pointer are loaded once, outside that loop.
    fn plan_prefetch(&mut self) {
        use deem_compiler::opt::cfg;
        let f = self.f;
        let dom = cfg::Dom::new(f);
        let loops = cfg::loops(f, &dom);
        let mut depth = vec![0usize; f.blocks.len()];
        for l in &loops {
            for &b in &l.blocks {
                depth[b as usize] += 1;
            }
        }
        let defs = cfg::def_sites(f);
        let def_block = |v: ir::ValueId| -> Option<usize> {
            match defs[v as usize] {
                cfg::Def::Param(b, _) | cfg::Def::Inst(b, _) => Some(b as usize),
                cfg::Def::None => None,
            }
        };
        for (bi, blk) in f.blocks.iter().enumerate() {
            for i in &blk.insts {
                let x = match &i.op {
                    Op::Index(a, _) => *a,
                    Op::SetPath(r, ..) => *r,
                    _ => continue,
                };
                if self.tracked.contains(&x) || !native_arr(&f.value_types[x as usize]).is_some_and(flat) {
                    continue;
                }
                let d = if f.params.contains(&x) { Some(0) } else { def_block(x) };
                if let Some(d) = d {
                    // used inside a loop that does not contain the definition (another loop of the same
                    // depth counts: `p` carried through a sieve loop, then scanned by a second loop)
                    if depth[bi] > depth[d] || loops.iter().any(|l| l.blocks.contains(&(bi as u32)) && !l.blocks.contains(&(d as u32))) {
                        self.prefetch.insert(x);
                    }
                }
            }
        }
    }
    /// Make the array behind `p` the only reference to its buffer (copies when shared).
    fn ensure_unique(&mut self, k: char, p: Value) -> Value {
        use types::I64;
        let mf = trusted(&mut self.b);
        let strong = self.b.ins().load(I64, mf, p, -16);
        let weak = self.b.ins().load(I64, mf, p, -8);
        let sm = self.b.ins().iadd_imm_s(strong, -1);
        let wm = self.b.ins().iadd_imm_s(weak, -1);
        let both = self.b.ins().bor(sm, wm);
        let (slow, join) = (self.b.create_block(), self.b.create_block());
        let out = self.b.append_block_param(join, I64);
        self.b.set_cold_block(slow);
        self.b.ins().brif(both, slow, &[], join, &[BlockArg::from(p)]);
        self.b.switch_to_block(slow);
        let z = self.b.ins().iconst(I64, 0);
        let empty = self.arr_helper(k, "new", &[z, z]).unwrap();
        let np = self.arr_helper(k, "cat", &[p, empty]).unwrap();
        self.arr_helper(k, "drop", &[empty]);
        self.b.ins().jump(join, &[BlockArg::from(np)]);
        self.b.switch_to_block(join);
        out
    }
    fn arr_drop(&mut self, x: ir::ValueId) {
        if let Some(k) = self.ak(x) {
            let v = self.v(x);
            self.arr_helper(k, "drop", &[v]);
        }
    }
    /// Hand one reference of array value `x` to a consumer: move it if this is its
    /// last use (and not yet moved), otherwise clone it.
    fn take(&mut self, x: ir::ValueId) -> Value {
        let v = self.v(x);
        let Some(k) = self.ak(x) else { return v };
        if !self.after.contains(&x) && self.transferred.insert(x) {
            v
        } else {
            self.arr_helper(k, "clone", &[v]).unwrap()
        }
    }
    /// element value -> i64 bits for the array helpers
    fn bits(&mut self, x: ir::ValueId) -> Value {
        let v = self.v(x);
        match self.ty(x) {
            Type::Float => self.b.ins().bitcast(types::I64, MemFlagsData::new(), v),
            Type::Bool => self.b.ins().uextend(types::I64, v),
            _ => v,
        }
    }
    fn from_bits(&mut self, k: char, v: Value) -> Value {
        match k {
            'f' => self.b.ins().bitcast(types::F64, MemFlagsData::new(), v),
            'b' => self.b.ins().ireduce(types::I8, v),
            _ => v,
        }
    }
    /// Arguments for CFG edge `from -> to`: transfer/clone array args, release arrays that die on this edge.
    fn edge(&mut self, from: u32, to: u32, args: &[ir::ValueId]) -> Vec<Value> {
        let live_to = self.live_in[to as usize].clone();
        let mut owned: Vec<ir::ValueId> = self.live_out[from as usize].iter().copied().collect();
        for &a in args {
            if self.ak(a).is_some() && !owned.contains(&a) {
                owned.push(a);
            }
        }
        owned.sort();
        let mut moved: HashSet<ir::ValueId> = HashSet::new();
        let mut out = Vec::new();
        let mut was_moved = vec![false; args.len()];
        for (i, &a) in args.iter().enumerate() {
            let v = self.v(a);
            match self.ak(a) {
                Some(k) => {
                    let again = args[i + 1..].contains(&a);
                    if !live_to.contains(&a) && !again && moved.insert(a) {
                        out.push(v);
                        was_moved[i] = true;
                    } else {
                        out.push(self.arr_helper(k, "clone", &[v]).unwrap());
                    }
                }
                None => out.push(v),
            }
        }
        // tracked parameters of the target: make the array unique once on the way in and pass
        // its (length, data pointer) along
        if !self.tracked.is_empty() {
            let params = self.f.blocks[to as usize].params.clone();
            let mut extra = Vec::new();
            for (i, p) in params.iter().enumerate() {
                if !self.tracked.contains(p) {
                    continue;
                }
                let a = args[i];
                let k = self.ak(a).unwrap();
                let known = if was_moved[i] && self.uniq.contains(&a) { self.desc.get(&a).copied() } else { None };
                let (l, d) = match known {
                    Some(ld) => ld,
                    None => {
                        if !(was_moved[i] && self.uniq.contains(&a)) {
                            out[i] = self.ensure_unique(k, out[i]);
                        }
                        let (ptr_off, len_off) = self.refs.arr_layout().unwrap();
                        let mf = trusted(&mut self.b);
                        let l = self.b.ins().load(types::I64, mf, out[i], len_off);
                        let d = self.b.ins().load(types::I64, mf, out[i], ptr_off);
                        (l, d)
                    }
                };
                extra.push(l);
                extra.push(d);
            }
            out.extend(extra);
        }
        for x in owned {
            if !live_to.contains(&x) && !moved.contains(&x) {
                self.arr_drop(x);
            }
        }
        out
    }

    fn inst(&mut self, inst: &ir::Inst) {
        // a wrapped value must not reach memory, a call, output or a trap of its own
        let arith = matches!(&inst.op, Op::Const(_) | Op::Un(..)) || matches!(&inst.op, Op::Bin(k, ..) if matches!(k, BinK::IAdd | BinK::ISub | BinK::IMul | BinK::IAnd | BinK::IShl | BinK::IShr | BinK::ICmp(_) | BinK::FAdd | BinK::FSub | BinK::FMul | BinK::FCmp(_)));
        if !arith {
            self.flush_overflow();
        }
        self.transferred.clear();
        if !self.arr_inst(inst) {
            self.scalar_inst(inst);
        }
        // release array operands that die here and were not handed over
        let mut seen = HashSet::new();
        for x in inst.op.operands() {
            if self.ak(x).is_some() && seen.insert(x) && !self.after.contains(&x) && !self.transferred.contains(&x) {
                self.arr_drop(x);
            }
        }
        for d in inst.defs() {
            if self.ak(d).is_some() && !self.after.contains(&d) {
                self.arr_drop(d);
            }
        }
    }

    /// Instructions that involve arrays (or calls, whose array arguments must be handed over).
    fn arr_inst(&mut self, inst: &ir::Inst) -> bool {
        use types::I64;
        let dk = if inst.dst != NO_VALUE { self.ak(inst.dst) } else { None };
        let res: Value = match &inst.op {
            Op::Undef if dk.is_some() => {
                let z = self.b.ins().iconst(I64, 0);
                self.arr_helper(dk.unwrap(), "new", &[z, z]).unwrap()
            }
            Op::Index(a, i) => {
                let k = self.ak(*a).unwrap();
                let (av, iv) = (self.v(*a), self.v(*i));
                if let Some(lay) = self.refs.arr_layout().filter(|_| flat(k)) {
                    // inline: bounds check (negative = from the end) + one load
                    let addr = self.elem_addr(k, *a, av, iv, *i, lay);
                    let mf = trusted(&mut self.b);
                    if k == 'b' {
                        self.b.ins().load(types::I8, mf, addr, 0)
                    } else if k == 'f' {
                        // load straight into a float register (no integer round trip)
                        self.b.ins().load(types::F64, mf, addr, 0)
                    } else {
                        let r = self.b.ins().load(I64, mf, addr, 0);
                        self.from_bits(k, r)
                    }
                } else {
                    let r = self.arr_helper(k, "get", &[av, iv, self.errp]).unwrap();
                    self.check_err();
                    self.from_bits(k, r)
                }
            }
            Op::SetPath(r, path, val) if path.len() == 2 => {
                let k = self.ak(*r).unwrap();
                let (ir::PathElem::Index(i), ir::PathElem::Index(j)) = (path[0].clone(), path[1].clone()) else { unreachable!() };
                let rv = self.take(*r);
                let (iv, jv, bv) = (self.v(i), self.v(j), self.bits(*val));
                let out = self.arr_helper(k, "set2", &[rv, iv, jv, bv, self.errp]).unwrap();
                self.check_err();
                out
            }
            Op::SetPath(r, path, val) => {
                let k = self.ak(*r).unwrap();
                let ir::PathElem::Index(i) = path[0] else { unreachable!() };
                let r0 = self.v(*r);
                let rv = self.take(*r);
                let iv = self.v(i);
                let bv = if flat(k) { self.bits(*val) } else { self.take(*val) };
                if let Some(lay) = self.refs.arr_layout().filter(|_| flat(k)) {
                    // bounds check first (shared with an earlier read of the same element in this block),
                    // then an inline store when this is the only reference (strong==1, weak==1);
                    // otherwise the helper copies the array first (copy-on-write)
                    let addr = self.elem_addr(k, *r, r0, iv, i, lay);
                    let mf = trusted(&mut self.b);
                    if self.uniq.contains(r) {
                        // sole owner by construction (checked once before the loop): store in place
                        let sv = if k == 'b' {
                            self.b.ins().ireduce(types::I8, bv)
                        } else if k == 'f' {
                            self.v(*val)
                        } else {
                            bv
                        };
                        self.b.ins().store(mf, sv, addr, 0);
                        if let Some(&d) = self.desc.get(r) {
                            self.desc.insert(inst.dst, d);
                        }
                        self.vals[inst.dst as usize] = Some(rv);
                        return true;
                    }
                    let strong = self.b.ins().load(I64, mf, rv, -16);
                    let weak = self.b.ins().load(I64, mf, rv, -8);
                    // unique iff strong == 1 and weak == 1: one test of (strong-1)|(weak-1)
                    let sm = self.b.ins().iadd_imm_s(strong, -1);
                    let wm = self.b.ins().iadd_imm_s(weak, -1);
                    let both = self.b.ins().bor(sm, wm);
                    let (fast, slow, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                    let out = self.b.append_block_param(join, I64);
                    self.b.ins().brif(both, slow, &[], fast, &[]);
                    self.b.switch_to_block(fast);
                    let sv = if k == 'b' {
                        self.b.ins().ireduce(types::I8, bv)
                    } else if k == 'f' {
                        self.v(*val)
                    } else {
                        bv
                    };
                    self.b.ins().store(mf, sv, addr, 0);
                    self.b.ins().jump(join, &[BlockArg::from(rv)]);
                    self.b.switch_to_block(slow);
                    let o = self.arr_helper(k, "set", &[rv, iv, bv, self.errp]).unwrap();
                    self.check_err();
                    self.b.ins().jump(join, &[BlockArg::from(o)]);
                    self.b.switch_to_block(join);
                    out
                } else {
                    let out = self.arr_helper(k, "set", &[rv, iv, bv, self.errp]).unwrap();
                    self.check_err();
                    out
                }
            }
            Op::Array(xs) => {
                let k = dk.unwrap();
                let z = self.b.ins().iconst(I64, 0);
                let mut p = self.arr_helper(k, "new", &[z, z]).unwrap();
                for &x in xs {
                    let bv = self.bits(x);
                    p = self.arr_helper(k, "push", &[p, bv]).unwrap();
                }
                p
            }
            Op::Bin(BinK::AAdd, a, b) => {
                let k = self.ak(*a).unwrap();
                let av = self.take(*a);
                let bv = self.v(*b);
                self.arr_helper(k, "cat", &[av, bv]).unwrap()
            }
            Op::CallB(Builtin::Len, args) => {
                let k = self.ak(args[0]).unwrap();
                let av = self.v(args[0]);
                match self.refs.arr_layout().filter(|_| flat(k)) {
                    Some((_, len_off)) => self.len_of(args[0], av, len_off),
                    None => self.arr_helper(k, "len", &[av]).unwrap(),
                }
            }
            Op::CallB(Builtin::Sum, args) if self.ak(args[0]).is_some() => {
                let k = self.ak(args[0]).unwrap();
                let av = self.v(args[0]);
                if k == 'i' {
                    // checked: an overflow stops the program (R0112)
                    let r = self.helper("deem_arri_sum_checked", &[av, self.errp]).unwrap();
                    self.check_err();
                    r
                } else {
                    let r = self.arr_helper(k, "sum", &[av]).unwrap();
                    self.from_bits(k, r)
                }
            }
            Op::CallB(Builtin::Sort, args) => {
                let k = self.ak(args[0]).unwrap();
                let av = self.take(args[0]);
                self.arr_helper(k, "sort", &[av]).unwrap()
            }
            Op::CallB(Builtin::Push, args) => {
                let k = self.ak(args[0]).unwrap();
                let av = self.take(args[0]);
                let bv = if flat(k) { self.bits(args[1]) } else { self.take(args[1]) };
                if let Some((ptr_off, len_off)) = self.refs.arr_layout().filter(|_| flat(k)) {
                    // inline when this is the only reference and there is room: one store and
                    // a length update; otherwise the helper grows or copies the array
                    let cap_off = 24 - ptr_off - len_off;
                    let mf = trusted(&mut self.b);
                    let strong = self.b.ins().load(I64, mf, av, -16);
                    let weak = self.b.ins().load(I64, mf, av, -8);
                    let len = self.b.ins().load(I64, mf, av, len_off);
                    let cap = self.b.ins().load(I64, mf, av, cap_off);
                    let s1 = self.b.ins().icmp_imm_u(IntCC::Equal, strong, 1);
                    let w1 = self.b.ins().icmp_imm_u(IntCC::Equal, weak, 1);
                    let room = self.b.ins().icmp(IntCC::UnsignedLessThan, len, cap);
                    let uniq = self.b.ins().band(s1, w1);
                    let ok = self.b.ins().band(uniq, room);
                    let (fast, slow, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                    let out = self.b.append_block_param(join, I64);
                    self.b.ins().brif(ok, fast, &[], slow, &[]);
                    self.b.switch_to_block(fast);
                    let mf = trusted(&mut self.b);
                    let data = self.b.ins().load(I64, mf, av, ptr_off);
                    let off = if k == 'b' { len } else { self.b.ins().ishl_imm_u(len, 3) };
                    let addr = self.b.ins().iadd(data, off);
                    let sv = if k == 'b' { self.b.ins().ireduce(types::I8, bv) } else { bv };
                    self.b.ins().store(mf, sv, addr, 0);
                    let len1 = self.b.ins().iadd_imm_s(len, 1);
                    self.b.ins().store(mf, len1, av, len_off);
                    self.b.ins().jump(join, &[BlockArg::from(av)]);
                    self.b.switch_to_block(slow);
                    let o = self.arr_helper(k, "push", &[av, bv]).unwrap();
                    self.b.ins().jump(join, &[BlockArg::from(o)]);
                    self.b.switch_to_block(join);
                    out
                } else {
                    self.arr_helper(k, "push", &[av, bv]).unwrap()
                }
            }
            Op::CallB(Builtin::Fill, args) => {
                let k = dk.unwrap();
                let n = self.v(args[0]);
                let bv = self.bits(args[1]);
                self.arr_helper(k, "new", &[n, bv]).unwrap()
            }
            Op::CallB(Builtin::Print, args) if args.iter().any(|&a| self.ak(a).is_some()) => {
                for (i, &x) in args.iter().enumerate() {
                    let last = i + 1 == args.len();
                    match self.ak(x) {
                        Some(k) => {
                            let v = self.v(x);
                            let l = self.b.ins().iconst(I64, last as i64);
                            self.arr_helper(k, "print", &[v, l]);
                        }
                        None => self.print_scalar(x, last),
                    }
                }
                self.b.ins().iconst(I64, 0)
            }
            Op::Call(c, args) if args.iter().any(|&a| self.ak(a).is_some()) || dk.is_some() => self.call_owned(*c, args),
            Op::ParCall(calls, dsts) if calls.iter().any(|c| c.1.iter().any(|&a| self.ak(a).is_some())) => {
                // Take/clone every argument before the first call: a callee that receives an
                // array by transfer frees it, so a later clone of the same value must not
                // happen after that call (use-after-free when two calls share one array).
                let prepared: Vec<Vec<Value>> = calls.iter().map(|(_, args)| args.iter().map(|&x| self.take(x)).collect()).collect();
                for (((c, _), d), mut a) in calls.iter().zip(dsts).zip(prepared) {
                    let fr = self.fref(Target::Ir(*c as usize));
                    a.push(self.errp);
                    let call = self.b.ins().call(fr, &a);
                    let r = self.b.inst_results(call)[0];
                    self.check_err();
                    self.vals[*d as usize] = Some(r);
                }
                return true;
            }
            _ => return false,
        };
        if inst.dst != NO_VALUE {
            self.vals[inst.dst as usize] = Some(res);
        }
        true
    }

    fn call_owned(&mut self, callee: ir::FuncId, args: &[ir::ValueId]) -> Value {
        let fr = self.fref(Target::Ir(callee as usize));
        let mut a: Vec<Value> = args.iter().map(|&x| self.take(x)).collect();
        a.push(self.errp);
        let c = self.b.ins().call(fr, &a);
        let r = self.b.inst_results(c)[0];
        self.check_err();
        r
    }

    fn scalar_inst(&mut self, inst: &ir::Inst) {
        use types::{F64, I64, I8};
        let res: Option<Value> = match &inst.op {
            Op::SetGlobal(g, v) => {
                let gv = self.b.ins().iconst(I64, *g as i64);
                let (kind, bits) = match self.ty(*v) {
                    Type::Float => (1, self.bits(*v)),
                    Type::Bool => (2, self.bits(*v)),
                    _ => (0, self.bits(*v)),
                };
                let kv = self.b.ins().iconst(I64, kind);
                self.helper("deem_global_set", &[gv, kv, bits]);
                None
            }
            Op::Global(g) => {
                let gv = self.b.ins().iconst(I64, *g as i64);
                let r = self.helper("deem_global_get", &[gv, self.errp]).unwrap();
                self.check_err();
                let k = match self.ty(inst.dst) {
                    Type::Float => 'f',
                    Type::Bool => 'b',
                    _ => 'i',
                };
                Some(self.from_bits(k, r))
            }
            Op::Const(c) => Some(match c {
                Const::Int(v) => self.b.ins().iconst(I64, *v),
                Const::Float(v) => self.b.ins().f64const(*v),
                Const::Bool(v) => self.b.ins().iconst(I8, *v as i64),
                _ => self.b.ins().iconst(I64, 0),
            }),
            Op::Undef => {
                let t = cl_ty(self.ty(inst.dst));
                Some(self.zero(t))
            }
            Op::Bin(k, a, bb) => {
                let (x, y) = (self.v(*a), self.v(*bb));
                let at = self.ty(*a).clone();
                Some(match k {
                    // checked: an overflow stops the program with R0112 (trap code 8)
                    // the result range is proven to fit: no check
                    BinK::IAdd | BinK::ISub | BinK::IMul if self.ranges.contains_key(&inst.dst) => match k {
                        BinK::IAdd => self.b.ins().iadd(x, y),
                        BinK::ISub => self.b.ins().isub(x, y),
                        _ => self.b.ins().imul(x, y),
                    },
                    // `i + 1` after `i < n` decided the branch here cannot overflow
                    BinK::IAdd if (self.iconsts.get(bb) == Some(&1) && self.below[self.cur].contains(a)) || (self.iconsts.get(a) == Some(&1) && self.below[self.cur].contains(bb)) => self.b.ins().iadd(x, y),
                    // both operands are non-negative with known upper bounds: the sum fits
                    BinK::IAdd if self.nonneg.contains(a) && self.nonneg.contains(bb) && self.ub_of(*a).zip(self.ub_of(*bb)).is_some_and(|(u, v)| u.checked_add(v).is_some()) => self.b.ins().iadd(x, y),
                    // adding a non-negative value overflowed iff the sum is below the other operand
                    BinK::IAdd if self.nonneg.contains(bb) || self.nonneg.contains(a) => {
                        let r = self.b.ins().iadd(x, y);
                        let base = if self.nonneg.contains(bb) { x } else { y };
                        let of = self.b.ins().icmp(IntCC::SignedLessThan, r, base);
                        self.note_overflow(of);
                        r
                    }
                    BinK::IAdd => self.checked_addsub(x, y, false),
                    BinK::ISub => self.checked_addsub(x, y, true),
                    BinK::IMul => {
                        let (r, of) = self.b.ins().smul_overflow(x, y);
                        self.note_overflow(of);
                        r
                    }
                    BinK::IDiv | BinK::IMod if self.iconsts.get(bb).map(|&c| c >= 2).unwrap_or(false) => self.int_div_const(x, self.iconsts[bb], *k == BinK::IMod),
                    BinK::IDiv => self.int_div(x, y, false),
                    BinK::IMod => self.int_div(x, y, true),
                    BinK::IPow => {
                        let r = self.helper("deem_ipow", &[x, y, self.errp]).unwrap();
                        self.check_err();
                        r
                    }
                    BinK::IShr => self.b.ins().sshr(x, y),
                    BinK::IShl => self.b.ins().ishl(x, y),
                    BinK::IAnd => self.b.ins().band(x, y),
                    BinK::FAdd => self.b.ins().fadd(x, y),
                    BinK::FSub => self.b.ins().fsub(x, y),
                    BinK::FMul => self.b.ins().fmul(x, y),
                    BinK::FDiv => {
                        let z = self.b.ins().f64const(0.0);
                        let is0 = self.b.ins().fcmp(FloatCC::Equal, y, z);
                        self.trap_if(is0, 1);
                        self.b.ins().fdiv(x, y)
                    }
                    BinK::FMod => {
                        let r = self.helper("deem_fmod", &[x, y, self.errp]).unwrap();
                        self.check_err();
                        r
                    }
                    BinK::FPow => self.helper("deem_fpow", &[x, y]).unwrap(),
                    BinK::ICmp(c) => self.b.ins().icmp(icc(*c), x, y),
                    BinK::FCmp(c) => self.b.ins().fcmp(fcc(*c), x, y),
                    BinK::Eq | BinK::Ne => {
                        let c = if *k == BinK::Eq { Cmp::Eq } else { Cmp::Ne };
                        match at {
                            Type::Float => self.b.ins().fcmp(fcc(c), x, y),
                            Type::Unit => self.b.ins().iconst(I8, (c == Cmp::Eq) as i64),
                            _ => self.b.ins().icmp(icc(c), x, y),
                        }
                    }
                    _ => unreachable!(),
                })
            }
            Op::Un(k, a) => {
                let x = self.v(*a);
                Some(match k {
                    UnK::INeg => {
                        let is_min = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
                        self.note_overflow(is_min);
                        self.b.ins().ineg(x)
                    }
                    UnK::FNeg => self.b.ins().fneg(x),
                    UnK::Not => self.b.ins().bxor_imm_s(x, 1),
                    UnK::IToF => self.b.ins().fcvt_from_sint(F64, x),
                    _ => unreachable!(),
                })
            }
            Op::Call(c, args) => Some(self.call_ir(*c, args)),
            Op::ParCall(calls, dsts) => {
                for ((c, args), d) in calls.iter().zip(dsts) {
                    let r = self.call_ir(*c, args);
                    self.vals[*d as usize] = Some(r);
                }
                None
            }
            Op::CallB(bi, args) => {
                let a: Vec<Value> = args.iter().map(|&x| self.v(x)).collect();
                let t0 = args.first().map(|&x| self.ty(x).clone()).unwrap_or(Type::Unit);
                Some(match bi {
                    Builtin::Print => {
                        if args.is_empty() {
                            let k = self.b.ins().iconst(I64, 4);
                            let z = self.b.ins().iconst(I64, 0);
                            let l = self.b.ins().iconst(I64, 1);
                            self.helper("deem_print", &[k, z, l]);
                        }
                        for (i, &x) in args.iter().enumerate() {
                            self.print_scalar(x, i + 1 == args.len());
                        }
                        self.b.ins().iconst(I64, 0)
                    }
                    Builtin::Sqrt => self.b.ins().sqrt(a[0]),
                    Builtin::Sin => self.helper("deem_sin", &a).unwrap(),
                    Builtin::Cos => self.helper("deem_cos", &a).unwrap(),
                    Builtin::Tan => self.helper("deem_tan", &a).unwrap(),
                    Builtin::Exp => self.helper("deem_exp", &a).unwrap(),
                    Builtin::Log => {
                        let r = self.helper("deem_log", &[a[0], self.errp]).unwrap();
                        self.check_err();
                        r
                    }
                    Builtin::Floor => {
                        let f = self.b.ins().floor(a[0]);
                        self.b.ins().fcvt_to_sint_sat(I64, f)
                    }
                    Builtin::Ceil => {
                        let f = self.b.ins().ceil(a[0]);
                        self.b.ins().fcvt_to_sint_sat(I64, f)
                    }
                    Builtin::Round => self.helper("deem_round", &a).unwrap(),
                    Builtin::Abs => match t0 {
                        Type::Float => self.b.ins().fabs(a[0]),
                        _ => self.b.ins().iabs(a[0]),
                    },
                    Builtin::Min | Builtin::Max => match t0 {
                        Type::Float => {
                            // interpreter: min(x,y) = y<x ? y : x ; max(x,y) = y>x ? y : x
                            let cc = if *bi == Builtin::Min { FloatCC::LessThan } else { FloatCC::GreaterThan };
                            let c = self.b.ins().fcmp(cc, a[1], a[0]);
                            self.b.ins().select(c, a[1], a[0])
                        }
                        _ => {
                            if *bi == Builtin::Min {
                                self.b.ins().smin(a[0], a[1])
                            } else {
                                self.b.ins().smax(a[0], a[1])
                            }
                        }
                    },
                    Builtin::Int => match t0 {
                        Type::Float => {
                            let r = self.helper("deem_f2i", &[a[0], self.errp]).unwrap();
                            self.check_err();
                            r
                        }
                        Type::Bool => self.b.ins().uextend(I64, a[0]),
                        _ => a[0],
                    },
                    Builtin::Float => match t0 {
                        Type::Int => self.b.ins().fcvt_from_sint(F64, a[0]),
                        _ => a[0],
                    },
                    Builtin::Rand => self.helper("deem_rand_f", &[]).unwrap(),
                    Builtin::Randint => self.helper("deem_randint_i", &a).unwrap(),
                    Builtin::Seed => {
                        self.helper("deem_seed_i", &a);
                        self.b.ins().iconst(I64, 0)
                    }
                    _ => unreachable!("unsupported builtin in native code"),
                })
            }
            _ => unreachable!("unsupported op in native code"),
        };
        if let (Some(r), true) = (res, inst.dst != NO_VALUE) {
            let want = cl_ty(self.ty(inst.dst));
            let have = self.b.func.dfg.value_type(r);
            let r = if want != have {
                if want == types::I64 && have == types::I8 {
                    self.b.ins().uextend(types::I64, r)
                } else {
                    self.zero(want)
                }
            } else {
                r
            };
            self.vals[inst.dst as usize] = Some(r);
        }
    }
}

fn icc(c: Cmp) -> IntCC {
    match c {
        Cmp::Eq => IntCC::Equal,
        Cmp::Ne => IntCC::NotEqual,
        Cmp::Lt => IntCC::SignedLessThan,
        Cmp::Le => IntCC::SignedLessThanOrEqual,
        Cmp::Gt => IntCC::SignedGreaterThan,
        Cmp::Ge => IntCC::SignedGreaterThanOrEqual,
    }
}
fn fcc(c: Cmp) -> FloatCC {
    match c {
        Cmp::Eq => FloatCC::Equal,
        Cmp::Ne => FloatCC::NotEqual,
        Cmp::Lt => FloatCC::LessThan,
        Cmp::Le => FloatCC::LessThanOrEqual,
        Cmp::Gt => FloatCC::GreaterThan,
        Cmp::Ge => FloatCC::GreaterThanOrEqual,
    }
}

/// Build the Cranelift IR for Deem function `fi` into `ctx.func`.
/// Innermost loops of the form `H(j, carried..): c = j < n; br c, body, exit` whose body indexes flat arrays
/// with the counter `j` itself (`a[j]`, `a[j] += x`), where each such array is either defined outside the loop or
/// is carried through the header and only ever rebuilt by single-index writes (its length never changes).
/// Such a loop can run in an unchecked copy for `j < min(n, lengths)` (see `Split`).
fn plan_splits(f: &ir::Function, nonneg: &HashSet<ir::ValueId>, alen: &HashMap<ir::ValueId, i64>, iconsts: &HashMap<ir::ValueId, i64>) -> Vec<Split> {
    use deem_compiler::opt::cfg;
    let dom = cfg::Dom::new(f);
    let loops = cfg::loops(f, &dom);
    let preds = f.preds();
    let defs = cfg::def_sites(f);
    let def_block = |v: ir::ValueId| -> Option<u32> {
        match defs[v as usize] {
            cfg::Def::Param(b, _) | cfg::Def::Inst(b, _) => Some(b),
            cfg::Def::None => None,
        }
    };
    let mut out: Vec<Split> = Vec::new();
    'next: for l in &loops {
        let h = l.header;
        if h == 0 || l.blocks.contains(&0) || out.iter().any(|s| s.header == h) {
            continue;
        }
        // innermost
        if loops.iter().any(|o| o.header != h && l.blocks.contains(&o.header)) {
            continue;
        }
        // single entry from a block that ends in a plain jump
        let outside: Vec<u32> = preds[h as usize].iter().copied().filter(|q| !l.blocks.contains(q)).collect();
        if outside.len() != 1 {
            continue;
        }
        let pre = outside[0];
        if !matches!(&f.blocks[pre as usize].term, Term::Jump(t, _) if *t == h) {
            continue;
        }
        let hb = &f.blocks[h as usize];
        let Term::Br(c, t, _, e, _) = &hb.term else { continue };
        if !l.blocks.contains(t) || l.blocks.contains(e) || hb.insts.len() != 1 {
            continue;
        }
        let Op::Bin(BinK::ICmp(Cmp::Lt), j, n) = &hb.insts[0].op else { continue };
        if hb.insts[0].dst != *c || !hb.params.contains(j) || !nonneg.contains(j) || f.value_types[*j as usize] != Type::Int {
            continue;
        }
        if def_block(*n).is_some_and(|b| l.blocks.contains(&b)) {
            continue;
        }
        // the preheader must not belong to another split loop (their copies are generated separately)
        if out.iter().any(|s| s.blocks.contains(&pre)) {
            continue;
        }
        // body: plain control flow that stays inside the loop; no loop-defined value (other than the header's) is used outside
        for &b in &l.blocks {
            if b == h {
                continue;
            }
            match &f.blocks[b as usize].term {
                Term::Jump(..) | Term::Br(..) => {}
                _ => continue 'next,
            }
            if f.blocks[b as usize].term.succs().iter().any(|s| !l.blocks.contains(s)) {
                continue 'next;
            }
        }
        for (bi, blk) in f.blocks.iter().enumerate() {
            if l.blocks.contains(&(bi as u32)) {
                continue;
            }
            let mut ops: Vec<ir::ValueId> = blk.term.operands();
            for i in &blk.insts {
                ops.extend(i.op.operands());
            }
            if ops.iter().any(|&v| def_block(v).is_some_and(|d| d != h && l.blocks.contains(&d))) {
                continue 'next;
            }
        }
        let entry_args: &[ir::ValueId] = match &f.blocks[pre as usize].term {
            Term::Jump(_, a) => a,
            _ => unreachable!(),
        };
        let back_args: Vec<&[ir::ValueId]> = preds[h as usize]
            .iter()
            .filter(|q| l.blocks.contains(q))
            .flat_map(|&q| match &f.blocks[q as usize].term {
                Term::Jump(_, a) => vec![a.as_slice()],
                Term::Br(_, t2, ta, e2, ea) => {
                    let mut v = vec![];
                    if *t2 == h {
                        v.push(ta.as_slice());
                    }
                    if *e2 == h {
                        v.push(ea.as_slice());
                    }
                    v
                }
                _ => vec![],
            })
            .collect();
        let mut rpo_blocks: Vec<u32> = f.rpo().into_iter().filter(|b| l.blocks.contains(b)).collect();
        rpo_blocks.retain(|&b| b != h);
        rpo_blocks.insert(0, h);
        // is `v` the header parameter `p` rebuilt only by single-index writes?
        let rebuilt_from = |mut v: ir::ValueId, p: ir::ValueId| -> bool {
            loop {
                if v == p {
                    return true;
                }
                let Some(b) = def_block(v) else { return false };
                if !l.blocks.contains(&b) {
                    return false;
                }
                let Some(i) = f.blocks[b as usize].insts.iter().find(|i| i.dst == v) else { return false };
                match &i.op {
                    Op::SetPath(src, path, _) if path.len() == 1 && matches!(path[0], ir::PathElem::Index(_)) => v = *src,
                    _ => return false,
                }
            }
        };
        let mut roots: Vec<ir::ValueId> = Vec::new();
        let mut derived: Vec<(ir::ValueId, ir::ValueId)> = Vec::new();
        for &b in &rpo_blocks {
            for i in &f.blocks[b as usize].insts {
                match &i.op {
                    Op::Index(a, ix) if ix == j && native_arr(&f.value_types[*a as usize]).is_some_and(flat) => roots.push(*a),
                    Op::SetPath(a, path, _) if path.len() == 1 && matches!(path[0], ir::PathElem::Index(_)) => {
                        derived.push((i.dst, *a));
                        if matches!(&path[0], ir::PathElem::Index(ix) if ix == j) && native_arr(&f.value_types[*a as usize]).is_some_and(flat) {
                            roots.push(*a);
                        }
                    }
                    _ => {}
                }
            }
        }
        let root_of = |x: ir::ValueId| -> ir::ValueId {
            let mut root = x;
            while let Some(&(_, src)) = derived.iter().find(|(d, _)| *d == root) {
                root = src;
            }
            root
        };
        let mut arrs: HashSet<ir::ValueId> = HashSet::new();
        let mut lens: Vec<LenSrc> = Vec::new();
        let mut tried: HashSet<ir::ValueId> = HashSet::new();
        for &x in &roots {
            let root = root_of(x);
            if !tried.insert(root) {
                continue;
            }
            // constant length that already covers the loop bound: the ordinary proof removes the checks
            if let (Some(&len), Some(&nc)) = (alen.get(&root), iconsts.get(n)) {
                if nc <= len {
                    continue;
                }
            }
            let ok = match hb.params.iter().position(|p| *p == root) {
                Some(k) => {
                    if entry_args.get(k).is_some() && back_args.iter().all(|a| a.get(k).is_some_and(|&v| rebuilt_from(v, root))) {
                        lens.push(LenSrc::Param(k));
                        true
                    } else {
                        false
                    }
                }
                None => {
                    if def_block(root).is_some_and(|b| l.blocks.contains(&b)) {
                        false
                    } else {
                        lens.push(LenSrc::Value(root));
                        true
                    }
                }
            };
            if ok {
                arrs.insert(root);
            }
        }
        // every single-index write result derived from an accepted array shares its length
        for &(d, _) in &derived {
            if arrs.contains(&root_of(d)) {
                arrs.insert(d);
            }
        }
        if arrs.is_empty() {
            continue;
        }
        out.push(Split { pre, header: h, blocks: rpo_blocks, counter: *j, bound: *n, arrs, lens, cblocks: HashMap::new(), lim: None });
    }
    out
}

fn build_function(refs: &mut dyn Refs, ctx: &mut Context, fctx: &mut FunctionBuilderContext, m: &ir::Module, fi: usize) {
    let f = &m.funcs[fi];
    ctx.func.signature = ir_sig(refs.call_conv(), f);
    ctx.func.name = UserFuncName::user(0, fi as u32);
    let b = FunctionBuilder::new(&mut ctx.func, fctx);
    let mut g = Gen { b, refs, m, f, vals: vec![None; f.value_types.len()], errp: Value::from_u32(0), trap_blocks: HashMap::new(), ret_ty: cl_ty(&f.ret), fref_cache: HashMap::new(), memo_key: None, live_in: vec![], live_out: vec![], transferred: HashSet::new(), after: HashSet::new(), pending_of: None, pending_sign: None, below: lt_facts(f), cur: 0, nonneg: HashSet::new(), alen: HashMap::new(), ubound: vec![], data_cache: HashMap::new(), idx_cache: HashMap::new(), len_cache: HashMap::new(), ranges: int_ranges(f), uniq: HashSet::new(), tracked: HashSet::new(), desc: HashMap::new(), prefetch: HashSet::new(), idom: vec![], cache_end: vec![], splits: vec![], fast: None, preds: f.preds(), iconsts: f.blocks.iter().flat_map(|b| b.insts.iter()).filter_map(|i| if let Op::Const(Const::Int(c)) = &i.op { Some((i.dst, *c)) } else { None }).collect() };
    let (li, lo) = arr_liveness(f);
    g.live_in = li;
    g.live_out = lo;
    let has_arrays = f.value_types.iter().any(|t| native_arr(t).is_some());
    let inline_arrays = has_arrays && g.refs.arr_layout().is_some();
    g.cache_end = vec![None; f.blocks.len()];
    g.idom = deem_compiler::opt::cfg::Dom::new(f).idom;
    if inline_arrays {
        g.nonneg = nonneg_values(f);
        g.alen = array_lengths(f, &g.iconsts);
        g.ubound = upper_bounds(f, &g.idom, &g.iconsts);
        let (u, t) = unique_arrays(f, &g.live_in, &g.live_out);
        g.uniq = u;
        g.tracked = t;
        g.plan_prefetch();
    }
    let blocks: Vec<_> = f.blocks.iter().map(|_| g.b.create_block()).collect();
    g.b.append_block_params_for_function_params(blocks[0]);
    let ps = g.b.block_params(blocks[0]).to_vec();
    for (k, &p) in f.params.iter().enumerate() {
        g.vals[p as usize] = Some(ps[k]);
    }
    g.errp = *ps.last().unwrap();
    for (bi, blk) in f.blocks.iter().enumerate().skip(1) {
        for &p in &blk.params {
            let v = g.b.append_block_param(blocks[bi], cl_ty(&f.value_types[p as usize]));
            g.vals[p as usize] = Some(v);
        }
        // tracked array parameters also receive (length, data pointer)
        for &p in &blk.params {
            if g.tracked.contains(&p) {
                let l = g.b.append_block_param(blocks[bi], types::I64);
                let d = g.b.append_block_param(blocks[bi], types::I64);
                g.desc.insert(p, (l, d));
            }
        }
    }
    if inline_arrays && std::env::var_os("DEEM_NOSPLIT").is_none() {
        g.splits = plan_splits(f, &g.nonneg, &g.alen, &g.iconsts);
        for sp in g.splits.iter_mut() {
            for &b in &sp.blocks {
                let cb = g.b.create_block();
                for &p in &f.blocks[b as usize].params {
                    g.b.append_block_param(cb, cl_ty(&f.value_types[p as usize]));
                }
                for &p in &f.blocks[b as usize].params {
                    if g.tracked.contains(&p) {
                        g.b.append_block_param(cb, types::I64);
                        g.b.append_block_param(cb, types::I64);
                    }
                }
                sp.cblocks.insert(b, cb);
            }
        }
    }
    let rpo = f.rpo();
    if f.memo {
        // prologue: cached result?
        g.b.switch_to_block(blocks[0]);
        let mut key = vec![g.b.ins().iconst(types::I64, fi as i64)];
        for &p in &f.params {
            let v = g.vals[p as usize].unwrap();
            key.push(if g.b.func.dfg.value_type(v) == types::I8 { g.b.ins().uextend(types::I64, v) } else { v });
        }
        while key.len() < 5 {
            key.push(g.b.ins().iconst(types::I64, 0));
        }
        let slot = g.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(cranelift_codegen::ir::StackSlotKind::ExplicitSlot, 8, 3));
        let outp = g.b.ins().stack_addr(types::I64, slot, 0);
        let mut args = key.clone();
        args.push(outp);
        let found = g.helper("deem_memo_get", &args).unwrap();
        let hit = g.b.create_block();
        let miss = g.b.create_block();
        g.b.ins().brif(found, hit, &[], miss, &[]);
        g.b.switch_to_block(hit);
        let bits = g.b.ins().load(types::I64, MemFlagsData::trusted(), outp, 0);
        let rv = match g.ret_ty {
            types::F64 => g.b.ins().bitcast(types::F64, MemFlagsData::new(), bits),
            types::I8 => g.b.ins().ireduce(types::I8, bits),
            _ => bits,
        };
        g.b.ins().return_(&[rv]);
        g.b.switch_to_block(miss);
        g.memo_key = Some(key);
    }
    for &b in &rpo {
        gen_block(&mut g, &blocks, &blocks, b, None, has_arrays, inline_arrays);
    }
    // unchecked copies of the split loops
    for si in 0..g.splits.len() {
        let sp_blocks = g.splits[si].blocks.clone();
        if g.splits[si].lim.is_none() {
            for b in &sp_blocks {
                let cb = g.splits[si].cblocks[b];
                g.b.switch_to_block(cb);
                let t = g.trap_block(3);
                g.b.ins().jump(t, &[]);
            }
            continue;
        }
        let mut tb = blocks.clone();
        for &b in &sp_blocks {
            tb[b as usize] = g.splits[si].cblocks[&b];
        }
        for &b in &sp_blocks {
            let ps = g.b.block_params(tb[b as usize]).to_vec();
            let params = &f.blocks[b as usize].params;
            for (k, &p) in params.iter().enumerate() {
                g.vals[p as usize] = Some(ps[k]);
            }
            let mut x = params.len();
            for &p in params {
                if g.tracked.contains(&p) {
                    g.desc.insert(p, (ps[x], ps[x + 1]));
                    x += 2;
                }
            }
        }
        g.fast = Some((g.splits[si].counter, g.splits[si].arrs.clone()));
        for &b in &sp_blocks {
            gen_block(&mut g, &tb, &blocks, b, Some(si), has_arrays, inline_arrays);
        }
        g.fast = None;
    }
    for (bi, blk) in blocks.iter().enumerate() {
        if !rpo.contains(&(bi as u32)) {
            g.b.switch_to_block(*blk);
            let t = g.trap_block(3);
            g.b.ins().jump(t, &[]);
        }
    }
    g.b.seal_all_blocks();
    let fc = g.refs.frontend_config();
    g.b.finalize(fc);
}

/// Generate the code of IR block `b` into the Cranelift block `tb[b]` (`tb` maps IR blocks to the Cranelift
/// blocks of this copy of the code: the original, or the unchecked copy of a split loop).
fn gen_block(g: &mut Gen, tb: &[cranelift_codegen::ir::Block], orig: &[cranelift_codegen::ir::Block], b: u32, copy: Option<usize>, has_arrays: bool, inline_arrays: bool) {
    let f = g.f;
    let blk = &f.blocks[b as usize];
    g.cur = b as usize;
    // array facts hold in every block dominated by the one that established them
    let st = if b == 0 { None } else { g.idom[b as usize].and_then(|d| g.cache_end[d as usize].clone()) };
    let st = st.unwrap_or_default();
    g.data_cache = st.data;
    g.idx_cache = st.idx;
    g.len_cache = st.len;
    if !(f.memo && b == 0) {
        g.b.switch_to_block(tb[b as usize]);
    }
    if inline_arrays {
        let ps: Vec<ir::ValueId> = if b == 0 { f.params.clone() } else { blk.params.clone() };
        for p in ps {
            if g.prefetch.contains(&p) {
                g.preload(p);
            }
        }
    }
    // array liveness after each instruction of this block
    let mut afters: Vec<HashSet<ir::ValueId>> = vec![HashSet::new(); blk.insts.len()];
    let mut start_live: HashSet<ir::ValueId> = HashSet::new();
    if has_arrays {
        let is_arr = |v: &ir::ValueId| native_arr(&f.value_types[*v as usize]).is_some();
        let mut live = g.live_out[b as usize].clone();
        live.extend(blk.term.operands().into_iter().filter(is_arr));
        for (k, i) in blk.insts.iter().enumerate().rev() {
            afters[k] = live.clone();
            for d in i.defs() {
                live.remove(&d);
            }
            live.extend(i.op.operands().into_iter().filter(is_arr));
        }
        start_live = live;
        // block (or function) parameters that are never used: release them
        let params: Vec<ir::ValueId> = if b == 0 { f.params.clone() } else { blk.params.clone() };
        for p in params {
            if is_arr(&p) && !start_live.contains(&p) {
                g.arr_drop(p);
            }
        }
    }
    let _ = &start_live;
    for (k, inst) in blk.insts.iter().enumerate() {
        g.after = std::mem::take(&mut afters[k]);
        g.inst(inst);
        if inline_arrays && inst.dst != NO_VALUE && g.prefetch.contains(&inst.dst) {
            g.preload(inst.dst);
        }
    }
    g.flush_overflow();
    g.cache_end[b as usize] = Some(CacheState { data: g.data_cache.clone(), idx: g.idx_cache.clone(), len: g.len_cache.clone() });
    if let Term::Br(c, t, ta, e, ea) = &blk.term {
        if copy.is_none_or(|si| g.splits[si].header != b) && std::env::var_os("DEEM_NOIFCONV").is_none() && g.try_ifconv(b, tb, *c, *t, ta, *e, ea) {
            return;
        }
    }
    match &blk.term {
        Term::Jump(t, args) => {
            let a = g.edge(b, *t, args);
            if let Some(si) = g.splits.iter().position(|sp| copy.is_none() && sp.pre == b && sp.header == *t) {
                // enter the unchecked copy with limit min(bound, lengths of the arrays indexed by the counter)
                let (_, len_off) = g.refs.arr_layout().unwrap();
                let mut lim = g.v(g.splits[si].bound);
                for src in g.splits[si].lens.clone() {
                    let l = match src {
                        LenSrc::Value(x) => {
                            let p = g.v(x);
                            g.len_of(x, p, len_off)
                        }
                        LenSrc::Param(k) => {
                            let mf = trusted(&mut g.b);
                            g.b.ins().load(types::I64, mf, a[k], len_off)
                        }
                    };
                    lim = g.b.ins().smin(lim, l);
                }
                g.splits[si].lim = Some(lim);
                let target = g.splits[si].cblocks[t];
                g.b.ins().jump(target, &bargs(&a));
            } else {
                g.b.ins().jump(tb[*t as usize], &bargs(&a));
            }
        }
        Term::Br(_, t, ta, _, _) if copy.is_some_and(|si| g.splits[si].header == b) => {
            // header of the unchecked copy: continue while counter < limit, otherwise hand the state to the checked header
            let sp = &g.splits[copy.unwrap()];
            let (lim, counter) = (sp.lim.unwrap(), sp.counter);
            let own: Vec<Value> = g.b.block_params(tb[b as usize]).to_vec();
            let cv = g.v(counter);
            let c2 = g.b.ins().icmp(IntCC::SignedLessThan, cv, lim);
            let e1 = g.b.create_block();
            g.b.ins().brif(c2, e1, &[], orig[b as usize], &bargs(&own));
            g.b.switch_to_block(e1);
            let a1 = g.edge(b, *t, ta);
            g.b.ins().jump(tb[*t as usize], &bargs(&a1));
        }
        Term::Br(c, t, ta, e, ea) if has_arrays => {
            let cv = g.v(*c);
            let (e1, e2) = (g.b.create_block(), g.b.create_block());
            g.b.ins().brif(cv, e1, &[], e2, &[]);
            g.b.switch_to_block(e1);
            let a1 = g.edge(b, *t, ta);
            g.b.ins().jump(tb[*t as usize], &bargs(&a1));
            g.b.switch_to_block(e2);
            let a2 = g.edge(b, *e, ea);
            g.b.ins().jump(tb[*e as usize], &bargs(&a2));
        }
        Term::Br(c, t, ta, e, ea) => {
            let cv = g.v(*c);
            let a1: Vec<Value> = ta.iter().map(|&x| g.v(x)).collect();
            let a2: Vec<Value> = ea.iter().map(|&x| g.v(x)).collect();
            g.b.ins().brif(cv, tb[*t as usize], &bargs(&a1), tb[*e as usize], &bargs(&a2));
        }
        Term::Ret(v) => {
            let r = g.v(*v);
            let want = g.ret_ty;
            let r = if g.b.func.dfg.value_type(r) != want { g.zero(want) } else { r };
            if let Some(key) = g.memo_key.clone() {
                let bits = match want {
                    types::F64 => g.b.ins().bitcast(types::I64, MemFlagsData::new(), r),
                    types::I8 => g.b.ins().uextend(types::I64, r),
                    _ => r,
                };
                let mut args = key;
                args.push(bits);
                g.helper("deem_memo_put", &args);
            }
            g.b.ins().return_(&[r]);
        }
        Term::Unreachable => {
            let t = g.trap_block(3);
            g.b.ins().jump(t, &[]);
        }
        Term::TryEnter(..) => unreachable!(),
    }
}

/// Uniform trampoline: `fn(args: *const u64, out: *mut u64) -> u64 (error code)`.
fn build_trampoline(refs: &mut dyn Refs, ctx: &mut Context, fctx: &mut FunctionBuilderContext, m: &ir::Module, fi: usize) {
    let f = &m.funcs[fi];
    let cc = refs.call_conv();
    ctx.func.signature = tramp_sig(cc);
    ctx.func.name = UserFuncName::user(1, fi as u32);
    let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
    let e = b.create_block();
    b.append_block_params_for_function_params(e);
    b.switch_to_block(e);
    let ps = b.block_params(e).to_vec();
    let (argp, outp) = (ps[0], ps[1]);
    let slot = b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(cranelift_codegen::ir::StackSlotKind::ExplicitSlot, 8, 3));
    let errp = b.ins().stack_addr(types::I64, slot, 0);
    let z32 = b.ins().iconst(types::I32, 0);
    let mft = trusted(&mut b);
    let mfp = plain(&mut b);
    b.ins().store(mft, z32, errp, 0);
    let mut args = Vec::new();
    for (k, &p) in f.params.iter().enumerate() {
        let raw = b.ins().load(types::I64, mft, argp, (k * 8) as i32);
        let v = match f.value_types[p as usize] {
            Type::Float => b.ins().bitcast(types::F64, mfp, raw),
            Type::Bool => b.ins().ireduce(types::I8, raw),
            _ => raw,
        };
        args.push(v);
    }
    args.push(errp);
    let fr = refs.func_ref(Target::Ir(fi), ir_sig(cc, f), &mut b);
    let c = b.ins().call(fr, &args);
    let r = b.inst_results(c)[0];
    let out = match f.ret {
        Type::Float => b.ins().bitcast(types::I64, mfp, r),
        Type::Bool => b.ins().uextend(types::I64, r),
        _ => r,
    };
    b.ins().store(mft, out, outp, 0);
    let ev = b.ins().load(types::I32, mft, errp, 0);
    let ev = b.ins().uextend(types::I64, ev);
    b.ins().return_(&[ev]);
    b.seal_all_blocks();
    b.finalize(refs.frontend_config());
}

fn isa(pic: bool) -> Result<OwnedTargetIsa, String> {
    let mut fb = settings::builder();
    fb.set("opt_level", "speed").unwrap();
    if std::env::var_os("DEEM_VERIFY").is_none() {
        fb.set("enable_verifier", "false").unwrap();
    }
    if let Ok(a) = std::env::var("DEEM_RA") {
        fb.set("regalloc_algorithm", &a).unwrap();
    }
    fb.set("use_colocated_libcalls", "false").unwrap();
    fb.set("is_pic", if pic { "true" } else { "false" }).unwrap();
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(fb)).map_err(|e| e.to_string())
}

/// Compile all eligible functions to native code in memory.
/// The in-process loader handles x86-64 relocations and Windows/Linux memory mapping only;
/// elsewhere (macOS, Apple Silicon, other arches) `--jit` falls back to the interpreter.
pub const JIT_SUPPORTED: bool = cfg!(all(target_arch = "x86_64", any(target_os = "windows", target_os = "linux")));

pub fn jit(m: &ir::Module) -> Result<Jit, String> {
    if !JIT_SUPPORTED {
        return Err(format!("JIT is not supported on {}-{} yet; running in the interpreter", std::env::consts::OS, std::env::consts::ARCH));
    }
    let tp0 = std::time::Instant::now();
    let lowered = hof::lower(m);
    let m = lowered.as_ref().unwrap_or(m);
    let mut ok = eligible_in(m);
    // functions that the entry cannot reach (e.g. originals replaced by fused versions) are not compiled
    let mut seen = vec![false; m.funcs.len()];
    let mut stack = vec![m.entry as usize];
    seen[m.entry as usize] = true;
    while let Some(fi) = stack.pop() {
        for i in m.funcs[fi].blocks.iter().flat_map(|b| b.insts.iter()) {
            let mut mark = |c: u32| {
                if !seen[c as usize] {
                    seen[c as usize] = true;
                    stack.push(c as usize);
                }
            };
            match &i.op {
                Op::Call(c, _) | Op::Closure(c, _) => mark(*c),
                Op::ParCall(cs, _) => cs.iter().for_each(|c| mark(c.0)),
                _ => {}
            }
        }
    }
    for (o, s) in ok.iter_mut().zip(&seen) {
        *o = *o && *s;
    }
    let mut needs_tramp = vec![false; m.funcs.len()];
    needs_tramp[m.entry as usize] = true;
    for (gi, g) in m.funcs.iter().enumerate() {
        for i in g.blocks.iter().flat_map(|b| b.insts.iter()) {
            match &i.op {
                Op::Closure(c, _) => needs_tramp[*c as usize] = true,
                Op::Call(c, _) if !ok[gi] => needs_tramp[*c as usize] = true,
                Op::ParCall(cs, _) if !ok[gi] => cs.iter().for_each(|c| needs_tramp[c.0 as usize] = true),
                _ => {}
            }
        }
    }
    let tp1 = tp0.elapsed();
    let isa = isa(false)?;
    let tp2 = tp0.elapsed();
    let mut refs = JitRefs { cc: isa.default_call_conv(), fc: isa.frontend_config() };
    let mut ctx = Context::new();
    let mut fctx = FunctionBuilderContext::new();
    let mut units: Vec<loader::Unit> = Vec::new();
    for fi in 0..m.funcs.len() {
        if !ok[fi] {
            continue;
        }
        // only functions that interpreted code can reach need an entry from the interpreter:
        // the program entry, closure targets and callees of non-native callers
        for tramp in [false, true] {
            if tramp && !needs_tramp[fi] {
                continue;
            }
            ctx.clear();
            if tramp {
                build_trampoline(&mut refs, &mut ctx, &mut fctx, m, fi);
            } else {
                build_function(&mut refs, &mut ctx, &mut fctx, m, fi);
            }
            if !tramp && std::env::var_os("DEEM_CLIF").is_some() {
                eprintln!("{}", ctx.func.display());
            }
            let names: Vec<UserExternalName> = ctx.func.params.user_named_funcs().values().cloned().collect();
            if !tramp && std::env::var_os("DEEM_CLIF").is_some() {
                ctx.set_disasm(true);
            }
            let tq = std::time::Instant::now();
            let code = ctx.compile(&*isa, &mut Default::default()).map_err(|e| format!("codegen of {}: {:?}", m.funcs[fi].name, e.inner))?;
            if std::env::var_os("DEEM_PHASES").is_some() { eprintln!("  {} tramp={} {:.2}", m.funcs[fi].name, tramp, tq.elapsed().as_secs_f64()*1e3); }
            if !tramp {
                if let Some(v) = code.vcode.as_ref().filter(|_| std::env::var_os("DEEM_CLIF").is_some()) {
                    eprintln!("{}", v);
                }
            }
            let mut relocs = Vec::new();
            for r in code.buffer.relocs() {
                let target = match &r.target {
                    cranelift_codegen::RelocTarget::ExternalName(ExternalName::User(nr)) => {
                        let un = &names[nr.index()];
                        match un.namespace {
                            0 => Target::Ir(un.index as usize),
                            1 => Target::Tramp(un.index as usize),
                            _ => Target::Helper(un.index as usize),
                        }
                    }
                    t => return Err(format!("unsupported relocation target {:?}", t)),
                };
                relocs.push(loader::Rel { offset: r.offset, kind: r.kind, target, addend: r.addend });
            }
            units.push(loader::Unit { id: if tramp { Target::Tramp(fi) } else { Target::Ir(fi) }, code: code.code_buffer().to_vec(), relocs });
        }
    }
    let helper_addrs: Vec<*const u8> = HELPERS
        .iter()
        .map(|(name, _, _)| deem_runtime::native::symbols().into_iter().find(|(n, _)| n == name).map(|(_, p)| p).expect("helper symbol"))
        .collect();
    let tp3 = tp0.elapsed();
    let (mem, addrs) = loader::load(&units, &helper_addrs)?;
    if std::env::var_os("DEEM_PHASES").is_some() { eprintln!("jit: eligible {:.2} isa {:.2} codegen-until {:.2} load-end {:.2}", tp1.as_secs_f64()*1e3, (tp2-tp1).as_secs_f64()*1e3, tp3.as_secs_f64()*1e3, tp0.elapsed().as_secs_f64()*1e3); }
    let mut entries = vec![None; m.funcs.len()];
    let mut compiled = 0;
    for fi in 0..m.funcs.len() {
        if let Some(p) = addrs.get(&Target::Tramp(fi)) {
            entries[fi] = Some(NativeEntry { ptr: unsafe { std::mem::transmute::<*const u8, unsafe extern "C" fn(*const u64, *mut u64) -> u64>(*p) }, arity: m.funcs[fi].params.len() });
            compiled += 1;
        }
    }
    let code_bytes = units.iter().map(|u| u.code.len()).sum();
    Ok(Jit { entries, compiled, code_bytes, _mem: Some(mem) })
}

const STUB: &str = include_str!("aot_stub.rs");

/// Ahead-of-time compilation through LLVM: the program is written out as Rust source
/// (`rustgen`, which has its own, wider subset) and compiled by `rustc -O`.
pub fn aot_llvm(m: &ir::Module, out: &str) -> Result<String, String> {
    rustgen::aot_llvm(m, out, STUB)
}

/// Ahead-of-time compilation to a standalone executable. Requires the whole
/// program (its entry function) to be in the native subset; links the object
/// file with a small runtime stub using `rustc`.
pub fn aot(m: &ir::Module, out: &str) -> Result<String, String> {
    let _guard = AotGuard::new();
    let ok = eligible(m);
    if !ok[m.entry as usize] {
        let bad: Vec<String> = m.funcs.iter().enumerate().filter(|(i, _)| !ok[*i]).map(|(_, f)| f.name.clone()).collect();
        return Err(format!(
            "AOT supports programs in the native subset (int/float/bool, [int]/[float]/[bool] arrays, loops, recursion, math, print; no `??`, strings, maps or closures).\n  not native: {}\n  use `deem run --jit` (hybrid) or `deem compile` (binary IR) instead",
            bad.join(", ")
        ));
    }
    let t0 = std::time::Instant::now();
    let ob = cranelift_object::ObjectBuilder::new(isa(false)?, "deem_program", default_libcall_names()).map_err(|e| e.to_string())?;
    let mut module = cranelift_object::ObjectModule::new(ob);
    let cc = module.isa().default_call_conv();
    let mut ids = HashMap::new();
    for (i, _) in HELPERS.iter().enumerate() {
        if HELPERS[i].0.starts_with("deem_arrI_") || HELPERS[i].0.starts_with("deem_arrF_") || HELPERS[i].0 == "deem_global_set" {
            continue; // JIT-only helpers
        }
        let id = module.declare_function(HELPERS[i].0, Linkage::Import, &helper_sig(cc, i)).map_err(|e| e.to_string())?;
        ids.insert(Target::Helper(i), id);
    }
    for (fi, f) in m.funcs.iter().enumerate() {
        if ok[fi] {
            let (name, link) = if fi == m.entry as usize { ("deem_entry_raw".to_string(), Linkage::Export) } else { (format!("deemf{}", fi), Linkage::Local) };
            ids.insert(Target::Ir(fi), module.declare_function(&name, link, &ir_sig(cc, f)).map_err(|e| e.to_string())?);
        }
    }
    let mut refs = ObjRefs { module, ids };
    let mut ctx = Context::new();
    let mut fctx = FunctionBuilderContext::new();
    for fi in 0..m.funcs.len() {
        if ok[fi] {
            ctx.clear();
            build_function(&mut refs, &mut ctx, &mut fctx, m, fi);
            let id = refs.ids[&Target::Ir(fi)];
            refs.module.define_function(id, &mut ctx).map_err(|e| format!("{}: {:?}", m.funcs[fi].name, e))?;
        }
    }
    let product = refs.module.finish();
    let bytes = product.emit().map_err(|e| e.to_string())?;
    let codegen_ms = t0.elapsed().as_secs_f64() * 1e3;
    let tmp = std::env::temp_dir().join(format!("deem_aot_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let obj = tmp.join("program.o");
    let stub = tmp.join("deem_stub.rs");
    std::fs::write(&obj, &bytes).map_err(|e| e.to_string())?;
    std::fs::write(&stub, STUB).map_err(|e| e.to_string())?;
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let t1 = std::time::Instant::now();
    let st = std::process::Command::new(&rustc)
        .arg(&stub)
        .args(["-C", "opt-level=3", "-C", "panic=abort", "--edition", "2021", "-o", out])
        .arg("-C")
        .arg(format!("link-arg={}", obj.display()))
        .output()
        .map_err(|e| format!("cannot run `{}` to link the executable: {} (AOT needs a Rust toolchain at build time)", rustc, e))?;
    if !st.status.success() {
        return Err(format!("linking failed:\n{}", String::from_utf8_lossy(&st.stderr)));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(format!("wrote {} (object {} bytes, codegen {:.1} ms, link {:.0} ms, {} native functions)", out, bytes.len(), codegen_ms, t1.elapsed().as_secs_f64() * 1e3, ok.iter().filter(|x| **x).count()))
}
