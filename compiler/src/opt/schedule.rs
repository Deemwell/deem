//! Dependency analysis + parallel scheduling.
//!
//! Inside a basic block, calls to *pure* and *heavy* functions that do not
//! depend on each other are grouped into one `parallel{..}` instruction that
//! the runtime executes on a work-stealing thread pool. Grouping never crosses
//! an effectful or trapping instruction, so the observable behaviour (output
//! order, which error is reported) is identical to sequential execution.
//! Cheap operations are never parallelised: thread synchronisation (~µs)
//! costs more than they do.

use crate::ir::*;
use std::collections::HashSet;

pub fn run(m: &mut Module) -> usize {
    // memoized functions are cheap after the first call: do not fork for them
    let info: Vec<(bool, bool)> = m.funcs.iter().map(|f| (f.pure, f.heavy && !f.memo)).collect();
    let mut groups = 0;
    for f in m.funcs.iter_mut() {
        for bi in 0..f.blocks.len() {
            groups += schedule_block(&mut f.blocks[bi], &info);
        }
    }
    groups
}

fn is_member(op: &Op, info: &[(bool, bool)]) -> bool {
    matches!(op, Op::Call(c, _) if info[*c as usize].0 && info[*c as usize].1)
}

fn barrier(op: &Op, info: &[(bool, bool)]) -> bool {
    // anything that may trap or has effects ends a segment
    match op {
        Op::Call(c, _) => !info[*c as usize].0,
        Op::CallB(b, _) => b.effectful() || b.traps(),
        Op::CallInd(..) | Op::SetGlobal(..) | Op::TryExit | Op::Index(..) | Op::SetPath(..) | Op::Global(_) | Op::ParCall(..) => true,
        Op::Bin(k, _, _) => k.traps(),
        Op::Un(UnK::IterArr | UnK::RangeLo | UnK::RangeHi, _) => true,
        _ => false,
    }
}

fn schedule_block(b: &mut Block, info: &[(bool, bool)]) -> usize {
    let mut made = 0;
    let mut i = 0;
    while i < b.insts.len() {
        // find group starting at the first member at or after i
        if !is_member(&b.insts[i].op, info) {
            i += 1;
            continue;
        }
        let start = i;
        let mut members = vec![start];
        let mut tainted: HashSet<ValueId> = HashSet::new(); // values depending on members
        tainted.insert(b.insts[start].dst);
        let mut j = start + 1;
        while j < b.insts.len() {
            let ins = &b.insts[j];
            let deps = ins.op.operands().iter().any(|v| tainted.contains(v));
            if is_member(&ins.op, info) {
                if deps {
                    break;
                }
                members.push(j);
                tainted.insert(ins.dst);
            } else if barrier(&ins.op, info) {
                break;
            } else if deps && ins.dst != NO_VALUE {
                tainted.insert(ins.dst);
            }
            j += 1;
        }
        if members.len() < 2 {
            i = start + 1;
            continue;
        }
        let last = *members.last().unwrap();
        // rebuild [start..=last]: non-members not depending on members stay before,
        // the parallel group comes next, dependent non-members after.
        let segment: Vec<Inst> = b.insts.drain(start..=last).collect();
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut calls = Vec::new();
        let mut dsts = Vec::new();
        let mut dep: HashSet<ValueId> = HashSet::new();
        for ins in segment {
            if let Op::Call(c, args) = &ins.op {
                if is_member(&ins.op, info) {
                    calls.push((*c, args.clone()));
                    dsts.push(ins.dst);
                    dep.insert(ins.dst);
                    continue;
                }
            }
            if ins.op.operands().iter().any(|v| dep.contains(v)) {
                if ins.dst != NO_VALUE {
                    dep.insert(ins.dst);
                }
                after.push(ins);
            } else {
                before.push(ins);
            }
        }
        let n = before.len() + 1 + after.len();
        let mut rebuilt = before;
        rebuilt.push(Inst { dst: NO_VALUE, op: Op::ParCall(calls, dsts), kill: 0 });
        rebuilt.extend(after);
        for (k, ins) in rebuilt.into_iter().enumerate() {
            b.insts.insert(start + k, ins);
        }
        made += 1;
        i = start + n;
    }
    made
}
