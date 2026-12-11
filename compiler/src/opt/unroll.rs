//! Full unrolling of small counted loops of the canonical shape produced for
//! `@i:a..b{..}` with constant bounds and a straight-line body:
//!
//! ```text
//! pre:    jump header(lo, acc0..)
//! header(i, acc..): c = icmp.lt i, hi ; br c, body(), exit()
//! body:   ...straight line... ; jump latch()
//! latch:  i' = iadd i, 1 ; jump header(i', acc'..)
//! ```

use super::cfg::{const_of, def_sites, loops, Dom};
use crate::ir::*;
use std::collections::HashMap;

const MAX_TRIPS: i64 = 16;
const MAX_INSTS: usize = 256;

pub fn run(m: &mut Module) -> usize {
    let mut n = 0;
    for f in m.funcs.iter_mut() {
        while unroll_one(f) {
            n += 1;
            super::dce::remove_unreachable_fn(f);
        }
    }
    n
}

fn unroll_one(f: &mut Function) -> bool {
    let dom = Dom::new(f);
    let preds = f.preds();
    let defs = def_sites(f);
    for l in loops(f, &dom) {
        if l.blocks.len() > 3 || l.latches.len() != 1 {
            continue;
        }
        let h = l.header as usize;
        let outside: Vec<BlockId> = preds[h].iter().copied().filter(|p| !l.blocks.contains(p)).collect();
        if outside.len() != 1 {
            continue;
        }
        let pre = outside[0] as usize;
        let Term::Jump(_, pre_args) = f.blocks[pre].term.clone() else { continue };
        // header shape
        let hb = &f.blocks[h];
        let Term::Br(c, body, bargs, exit, eargs) = hb.term.clone() else { continue };
        if !bargs.is_empty() || !eargs.is_empty() || hb.insts.len() != 1 || hb.params.is_empty() {
            continue;
        }
        let Op::Bin(BinK::ICmp(Cmp::Lt), iv, hi) = hb.insts[0].op else { continue };
        if hb.insts[0].dst != c || !l.blocks.contains(&body) || l.blocks.contains(&exit) {
            continue;
        }
        let Some(k) = hb.params.iter().position(|&p| p == iv) else { continue };
        let (Some(Const::Int(lo)), Some(Const::Int(hiv))) = (const_of(f, &defs, pre_args[k]), const_of(f, &defs, hi)) else { continue };
        let trips = hiv - lo;
        if trips <= 0 || trips > MAX_TRIPS {
            continue;
        }
        // body (+ optional separate latch) must be straight-line and end in the latch jump to header
        let latch = l.latches[0];
        let chain: Vec<BlockId> = if latch == body {
            vec![body]
        } else {
            match f.blocks[body as usize].term {
                Term::Jump(t, ref a) if t == latch && a.is_empty() => vec![body, latch],
                _ => continue,
            }
        };
        let Term::Jump(t, ref latch_args) = f.blocks[latch as usize].term else { continue };
        if t != l.header {
            continue;
        }
        let latch_args = latch_args.clone();
        let size: usize = chain.iter().map(|&b| f.blocks[b as usize].insts.len()).sum();
        if size * trips as usize > MAX_INSTS {
            continue;
        }
        if chain.iter().any(|&b| f.blocks[b as usize].insts.iter().any(|i| matches!(i.op, Op::TryExit | Op::ParCall(..)))) {
            continue;
        }
        if f.blocks[exit as usize].params.len() != 0 {
            continue;
        }
        // perform the unroll into the preheader
        let hparams = f.blocks[h].params.clone();
        let mut cur: Vec<ValueId> = pre_args.clone();
        let mut out: Vec<Inst> = Vec::new();
        for _ in 0..trips {
            let mut vmap: HashMap<ValueId, ValueId> = HashMap::new();
            for (p, v) in hparams.iter().zip(cur.iter()) {
                vmap.insert(*p, *v);
            }
            for &b in &chain {
                for inst in &f.blocks[b as usize].insts {
                    let mut ni = inst.clone();
                    ni.op.map_operands(&mut |v| *vmap.get(&v).unwrap_or(&v));
                    ni.kill = 0;
                    if ni.dst != NO_VALUE {
                        let nv = f.value_types.len() as ValueId;
                        f.value_types.push(f.value_types[inst.dst as usize].clone());
                        vmap.insert(inst.dst, nv);
                        ni.dst = nv;
                    }
                    out.push(ni);
                }
            }
            cur = latch_args.iter().map(|v| *vmap.get(v).unwrap_or(v)).collect();
        }
        f.blocks[pre].insts.extend(out);
        f.blocks[pre].term = Term::Jump(exit, vec![]);
        // uses of header params after the loop refer to the final values
        let mut alias = HashMap::new();
        for (p, v) in hparams.iter().zip(cur.iter()) {
            alias.insert(*p, *v);
        }
        super::cfg::rewrite_uses(f, &alias);
        return true;
    }
    false
}
