//! Automatic memoization of pure tree-recursive functions.
//!
//! A function is memoized when the compiler has *proved* it pure (no effects,
//! no indirect calls), its parameters are 1–4 `int`/`bool` values (cheap,
//! exact keys), its result is a scalar, and it calls itself at least twice on
//! some path (tree recursion: exponential without a cache, e.g. naive
//! Fibonacci, path counting, partition numbers). Results are cached per
//! thread with a bounded table, so semantics are unchanged: a pure function
//! returns the same value for the same arguments, and calls that fail are
//! never cached. General-purpose compilers (rustc, clang) cannot do this —
//! they would have to prove purity and accept unbounded memory growth.

use crate::ir::*;
use crate::types::Type;

pub fn eligible(m: &Module, fi: usize) -> bool {
    let f = &m.funcs[fi];
    if !f.pure || f.ncaptures > 0 || f.params.is_empty() || f.params.len() > 4 {
        return false;
    }
    if !f.params.iter().all(|&p| matches!(f.value_types[p as usize], Type::Int | Type::Bool)) {
        return false;
    }
    if !matches!(f.ret, Type::Int | Type::Float | Type::Bool) {
        return false;
    }
    let self_calls: usize = f
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .map(|i| match &i.op {
            Op::Call(c, _) if *c as usize == fi => 1,
            Op::ParCall(cs, _) => cs.iter().filter(|c| c.0 as usize == fi).count(),
            _ => 0,
        })
        .sum();
    self_calls >= 2
}

pub fn run(m: &mut Module) -> usize {
    let flags: Vec<bool> = (0..m.funcs.len()).map(|i| eligible(m, i)).collect();
    let mut n = 0;
    for (f, on) in m.funcs.iter_mut().zip(flags) {
        f.memo = on;
        n += on as usize;
    }
    n
}
