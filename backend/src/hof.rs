//! Loop lowering of `map` / `filter` with a capture-free closure (`xs|:f`, `xs|?p`, `(a..<b)|:f`)
//! for native code: the builtin call becomes a counting loop that calls the closure's function
//! directly, so the function that contains the pipeline can itself be compiled natively. Only
//! the copy of the module that the native back end sees is changed; the interpreter keeps the
//! original (and its parallel `map`).

use deem_compiler::builtins::Builtin;
use deem_compiler::ir::{self, BinK, Block, Cmp, Const, Inst, Op, Term, NO_VALUE};
use deem_compiler::types::Type;

struct Site {
    block: usize,
    inst: usize,
    filter: bool,
    /// callee of the closure
    callee: ir::FuncId,
    /// `Some((lo, hi))` for a range source, None for an array source
    range: Option<(ir::ValueId, ir::ValueId)>,
    src: ir::ValueId,
}

fn def_of<'a>(f: &'a ir::Function, v: ir::ValueId) -> Option<&'a Inst> {
    f.blocks.iter().flat_map(|b| b.insts.iter()).find(|i| i.dst == v)
}

fn array_ty(t: &Type) -> bool {
    matches!(t, Type::Array(e) if matches!(&**e, Type::Int | Type::Float | Type::Bool) || matches!(&**e, Type::Array(x) if matches!(**x, Type::Int | Type::Float)))
}

fn find_site(m: &ir::Module, fi: usize) -> Option<Site> {
    let f = &m.funcs[fi];
    if f.uses_try {
        return None;
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let Op::CallB(bt @ (Builtin::Map | Builtin::Filter), args) = &i.op else { continue };
            if args.len() != 2 || !array_ty(&f.value_types[i.dst as usize]) {
                continue;
            }
            let Some(Inst { op: Op::Closure(callee, caps), .. }) = def_of(f, args[1]) else { continue };
            let g = &m.funcs[*callee as usize];
            if !caps.is_empty() || g.ncaptures != 0 || g.params.len() != 1 {
                continue;
            }
            let range = match def_of(f, args[0]) {
                Some(Inst { op: Op::Range(lo, hi), .. }) => Some((*lo, *hi)),
                _ => None,
            };
            if range.is_none() && !array_ty(&f.value_types[args[0] as usize]) {
                continue;
            }
            return Some(Site { block: bi, inst: ii, filter: matches!(bt, Builtin::Filter), callee: *callee, range, src: args[0] });
        }
    }
    None
}

fn new_val(f: &mut ir::Function, t: Type) -> ir::ValueId {
    f.value_types.push(t);
    (f.value_types.len() - 1) as ir::ValueId
}

fn push(b: &mut Block, f: &mut ir::Function, op: Op, t: Type) -> ir::ValueId {
    let d = new_val(f, t);
    b.insts.push(Inst { dst: d, op, kill: 0 });
    d
}

fn lower_site(m: &mut ir::Module, fi: usize, s: &Site) {
    let ret_t = m.funcs[s.callee as usize].ret.clone();
    let f = &mut m.funcs[fi];
    let orig = f.blocks[s.block].clone();
    let dst = orig.insts[s.inst].dst;
    let res_t = f.value_types[dst as usize].clone();
    let (l, body, exit) = (f.blocks.len() as u32, f.blocks.len() as u32 + 1, f.blocks.len() as u32 + 2);
    let blank = |term: Term| Block { params: vec![], insts: vec![], term, term_kill: 0 };

    // head: everything before the builtin
    let mut head = blank(Term::Unreachable);
    head.params = orig.params.clone();
    head.insts = orig.insts[..s.inst].to_vec();
    let (lo, hi) = match s.range {
        Some(r) => r,
        None => {
            let z = push(&mut head, f, Op::Const(Const::Int(0)), Type::Int);
            let n = push(&mut head, f, Op::CallB(Builtin::Len, vec![s.src]), Type::Int);
            (z, n)
        }
    };
    let init = push(&mut head, f, Op::Array(vec![]), res_t.clone());
    head.term = Term::Jump(l, vec![lo, init]);

    // loop header
    let i = new_val(f, Type::Int);
    let mut lb = blank(Term::Unreachable);
    lb.params = vec![i, dst];
    let c = push(&mut lb, f, Op::Bin(BinK::ICmp(Cmp::Lt), i, hi), Type::Bool);
    lb.term = Term::Br(c, body, vec![], exit, vec![]);

    // body
    let mut bb = blank(Term::Unreachable);
    let elem = if s.range.is_some() { i } else { push(&mut bb, f, Op::Index(s.src, i), match &f.value_types[s.src as usize] { Type::Array(e) => (**e).clone(), _ => Type::Unit }) };
    let one = push(&mut bb, f, Op::Const(Const::Int(1)), Type::Int);
    let i2 = push(&mut bb, f, Op::Bin(BinK::IAdd, i, one), Type::Int);
    let x = push(&mut bb, f, Op::Call(s.callee, vec![elem]), ret_t);
    let mut extra: Vec<Block> = vec![];
    if s.filter {
        // keep: push the element, skip: carry the accumulator on
        let (keep, skip) = (exit + 1, exit + 2);
        bb.term = Term::Br(x, keep, vec![], skip, vec![]);
        let mut kb = blank(Term::Unreachable);
        let acc2 = push(&mut kb, f, Op::CallB(Builtin::Push, vec![dst, elem]), res_t.clone());
        kb.term = Term::Jump(l, vec![i2, acc2]);
        extra.push(kb);
        extra.push(blank(Term::Jump(l, vec![i2, dst])));
    } else {
        let acc2 = push(&mut bb, f, Op::CallB(Builtin::Push, vec![dst, x]), res_t.clone());
        bb.term = Term::Jump(l, vec![i2, acc2]);
    }

    // exit: the rest of the original block
    let mut eb = blank(orig.term.clone());
    eb.term_kill = orig.term_kill;
    eb.insts = orig.insts[s.inst + 1..].to_vec();

    f.blocks[s.block] = head;
    f.blocks.push(lb);
    f.blocks.push(bb);
    f.blocks.push(eb);
    f.blocks.extend(extra);
    let _ = (body, NO_VALUE);
    // blocks that jumped on from the original block now see `exit` as their predecessor; edges carry
    // values only (block parameters), so nothing else changes
}

/// Drop `range` / closure values that no instruction uses any more.
fn drop_dead(f: &mut ir::Function) {
    loop {
        let mut used = vec![false; f.value_types.len()];
        for b in &f.blocks {
            for i in &b.insts {
                for o in i.op.operands() {
                    used[o as usize] = true;
                }
            }
            for o in b.term.operands() {
                used[o as usize] = true;
            }
        }
        let mut changed = false;
        for b in f.blocks.iter_mut() {
            let before = b.insts.len();
            b.insts.retain(|i| !(i.dst != NO_VALUE && !used[i.dst as usize] && matches!(i.op, Op::Range(..) | Op::Closure(..))));
            changed |= before != b.insts.len();
        }
        if !changed {
            break;
        }
    }
    let mut defined = vec![false; f.value_types.len()];
    for b in &f.blocks {
        for &p in &b.params {
            defined[p as usize] = true;
        }
        for i in &b.insts {
            for d in i.defs() {
                defined[d as usize] = true;
            }
        }
    }
    for &p in &f.params {
        defined[p as usize] = true;
    }
    for (v, d) in defined.iter().enumerate() {
        if !d {
            f.value_types[v] = Type::Unit;
        }
    }
}

/// The module with `map` / `filter` pipelines turned into loops (None when there is nothing to do).
pub fn lower(m: &ir::Module) -> Option<ir::Module> {
    let mut out: Option<ir::Module> = None;
    for fi in 0..m.funcs.len() {
        loop {
            let cur = out.as_ref().unwrap_or(m);
            let Some(s) = find_site(cur, fi) else { break };
            let mm = out.get_or_insert_with(|| m.clone());
            lower_site(mm, fi, &s);
        }
        if let Some(mm) = out.as_mut() {
            if mm.funcs[fi].blocks.len() != m.funcs[fi].blocks.len() {
                drop_dead(&mut mm.funcs[fi]);
            }
        }
    }
    out
}
