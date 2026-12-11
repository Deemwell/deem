//! Liveness analysis → "move at last use" flags (memory optimization).
//! When a container value dies at an instruction, the runtime moves it out of
//! its register instead of cloning it; with reference count 1, copy-on-write
//! updates (`a[i]=v`, `xs+=[v]`, `s+="x"`) then happen in place — O(1) instead
//! of O(n). This is the Deem analogue of Perceus-style reuse.

use crate::ir::*;
use std::collections::HashSet;

pub fn run(m: &mut Module) {
    for f in m.funcs.iter_mut() {
        run_fn(f);
    }
}

fn run_fn(f: &mut Function) {
    let n = f.blocks.len();
    let mut live_in: Vec<HashSet<ValueId>> = vec![HashSet::new(); n];
    let mut live_out: Vec<HashSet<ValueId>> = vec![HashSet::new(); n];
    // backward dataflow until fixpoint
    let order: Vec<BlockId> = f.rpo().into_iter().rev().collect();
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &order {
            let blk = &f.blocks[b as usize];
            let mut out: HashSet<ValueId> = HashSet::new();
            for s in blk.term.succs() {
                out.extend(live_in[s as usize].iter().copied());
            }
            let mut live = out.clone();
            for v in blk.term.operands() {
                live.insert(v);
            }
            for i in blk.insts.iter().rev() {
                for d in i.defs() {
                    live.remove(&d);
                }
                for v in i.op.operands() {
                    live.insert(v);
                }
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
    }
    // Values needed by a `??` handler must not be moved inside its try region
    // (the blocks dominated by the region's body block): if an instruction there
    // fails after consuming a value, the handler still sees the original.
    let dom = super::cfg::Dom::new(f);
    let mut protected: Vec<HashSet<ValueId>> = vec![HashSet::new(); n];
    for b in &f.blocks {
        if let Term::TryEnter(body, h) = b.term {
            for (bi, p) in protected.iter_mut().enumerate() {
                if dom.reachable(bi as BlockId) && dom.dominates(body, bi as BlockId) {
                    p.extend(live_in[h as usize].iter().copied());
                }
            }
        }
    }
    // only container-like values benefit; scalars are copied anyway
    let movable = |t: &crate::types::Type| !t.is_scalar();
    for b in 0..n {
        let mut live = live_out[b].clone();
        let blk = &mut f.blocks[b];
        let protected = &protected[b];
        // terminator
        let ops = blk.term.operands();
        let mut mask = 0u64;
        if let Term::Br(_, t, ta, e, ea) = &blk.term {
            // only one edge is taken: an argument dies on its own edge when the target does not
            // read it (the same array passed on both edges is moved on either)
            let mut k = 1;
            for (target, args) in [(*t, ta), (*e, ea)] {
                let dup = has_dups(args);
                for &v in args.iter() {
                    if !live_in[target as usize].contains(&v) && !protected.contains(&v) && !dup.contains(&v) && v != ops[0] && k < 64 && movable(&f.value_types[v as usize]) {
                        mask |= 1 << k;
                    }
                    k += 1;
                }
            }
            for &v in &ops {
                live.insert(v);
            }
        } else {
            let dup = has_dups(&ops);
            for (k, &v) in ops.iter().enumerate().rev() {
                if !live.contains(&v) && !protected.contains(&v) && !dup.contains(&v) && k < 64 && movable(&f.value_types[v as usize]) {
                    mask |= 1 << k;
                }
                live.insert(v);
            }
        }
        blk.term_kill = mask;
        for i in blk.insts.iter_mut().rev() {
            for d in i.defs() {
                live.remove(&d);
            }
            let ops = i.op.operands();
            let dup = has_dups(&ops);
            let mut mask = 0u64;
            for (k, &v) in ops.iter().enumerate() {
                if !live.contains(&v) && !protected.contains(&v) && !dup.contains(&v) && k < 64 && movable(&f.value_types[v as usize]) {
                    mask |= 1 << k;
                }
            }
            for &v in &ops {
                live.insert(v);
            }
            i.kill = mask;
        }
    }
}

fn has_dups(ops: &[ValueId]) -> HashSet<ValueId> {
    let mut seen = HashSet::new();
    let mut d = HashSet::new();
    for &v in ops {
        if !seen.insert(v) {
            d.insert(v);
        }
    }
    d
}
