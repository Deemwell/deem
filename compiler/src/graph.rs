//! Computation graph (ТЗ §3.3), derived from the IR — a separate level from
//! the text and binary representations.
//!
//! Nodes are IR values; edges are data dependencies plus *effect edges* that
//! keep effectful operations (IO, randomness, globals) in program order.
//! For each basic block we compute ASAP levels: nodes on the same level are
//! independent and could run in parallel. A cost model then says whether that
//! parallelism is worth exploiting (it usually is not for scalar arithmetic).

use crate::ir::*;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Debug)]
pub struct Node {
    pub value: ValueId,
    pub label: String,
    pub deps: Vec<usize>,
    pub level: usize,
    pub cost: u64,
    pub effect: bool,
}

#[derive(Clone, Debug)]
pub struct BlockGraph {
    pub block: BlockId,
    pub nodes: Vec<Node>,
    pub inputs: Vec<ValueId>,
}

pub struct FuncGraph {
    pub name: String,
    pub blocks: Vec<BlockGraph>,
}

/// Rough cost (in "simple instruction" units) used by the parallelism verdict.
pub fn op_cost(m: &Module, op: &Op) -> u64 {
    match op {
        Op::Const(_) | Op::Undef => 0,
        Op::Bin(..) | Op::Un(..) | Op::Field(..) | Op::Index(..) | Op::Range(..) | Op::Global(_) => 1,
        Op::Call(f, _) => {
            let g = &m.funcs[*f as usize];
            if g.heavy {
                10_000
            } else {
                g.inst_count() as u64 + 20
            }
        }
        Op::CallB(b, _) if crate::builtins::is_higher_order(*b) => 5_000,
        Op::CallB(..) => 30,
        Op::ParCall(cs, _) => cs.len() as u64 * 10_000,
        _ => 10,
    }
}

fn is_effect(m: &Module, op: &Op) -> bool {
    match op {
        Op::Call(f, _) => !m.funcs[*f as usize].pure,
        Op::CallB(b, _) => b.effectful(),
        Op::CallInd(..) | Op::SetGlobal(..) | Op::TryExit | Op::ParCall(..) => true,
        _ => false,
    }
}

pub fn build(m: &Module, fid: FuncId) -> FuncGraph {
    let f = &m.funcs[fid as usize];
    let mut blocks = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        let mut nodes: Vec<Node> = Vec::new();
        let mut idx: HashMap<ValueId, usize> = HashMap::new();
        let mut inputs = Vec::new();
        let mut last_effect: Option<usize> = None;
        for ins in &b.insts {
            if matches!(ins.op, Op::Const(Const::Unit)) {
                continue; // statement results: noise in the graph
            }
            let mut deps = Vec::new();
            for v in ins.op.operands() {
                match idx.get(&v) {
                    Some(&d) => deps.push(d),
                    None => {
                        if !inputs.contains(&v) {
                            inputs.push(v)
                        }
                    }
                }
            }
            let effect = is_effect(m, &ins.op);
            if effect {
                if let Some(e) = last_effect {
                    deps.push(e);
                }
            }
            deps.sort();
            deps.dedup();
            let level = deps.iter().map(|&d| nodes[d].level + 1).max().unwrap_or(0);
            let label = if ins.dst == NO_VALUE { m.print_op(&ins.op) } else { format!("v{} = {}", ins.dst, m.print_op(&ins.op)) };
            nodes.push(Node { value: ins.dst, label, deps, level, cost: op_cost(m, &ins.op), effect });
            for d in ins.defs() {
                idx.insert(d, nodes.len() - 1);
            }
            if effect {
                last_effect = Some(nodes.len() - 1);
            }
        }
        blocks.push(BlockGraph { block: bi as BlockId, nodes, inputs });
    }
    FuncGraph { name: f.name.clone(), blocks }
}

/// Synchronisation overhead of forking work to another thread, in cost units.
pub const FORK_COST: u64 = 2_000;

pub fn text(m: &Module, fid: FuncId) -> String {
    let g = build(m, fid);
    let mut s = format!("graph @{}\n", g.name);
    for b in &g.blocks {
        if b.nodes.is_empty() {
            continue;
        }
        let maxl = b.nodes.iter().map(|n| n.level).max().unwrap_or(0);
        let _ = writeln!(s, "  b{}{}:", b.block, if b.inputs.is_empty() { String::new() } else { format!("  (inputs: {})", b.inputs.iter().map(|v| format!("v{}", v)).collect::<Vec<_>>().join(", ")) });
        let mut width = 0;
        let mut worth = false;
        for l in 0..=maxl {
            let at: Vec<&Node> = b.nodes.iter().filter(|n| n.level == l).collect();
            let real: Vec<&&Node> = at.iter().filter(|n| n.cost > 0).collect();
            width = width.max(real.len());
            if real.iter().filter(|n| n.cost >= FORK_COST && !n.effect).count() >= 2 {
                worth = true;
            }
            let _ = writeln!(s, "    L{}: {}{}", l, at.iter().map(|n| n.label.clone()).collect::<Vec<_>>().join("  ║  "), if real.len() >= 2 { format!("   <- {} independent", real.len()) } else { String::new() });
        }
        let total: u64 = b.nodes.iter().map(|n| n.cost).sum();
        // critical path in cost units
        let mut cp = vec![0u64; b.nodes.len()];
        for (i, n) in b.nodes.iter().enumerate() {
            cp[i] = n.cost + n.deps.iter().map(|&d| cp[d]).max().unwrap_or(0);
        }
        let crit = cp.iter().copied().max().unwrap_or(0);
        let _ = writeln!(
            s,
            "    depth={} max-width={} work={} critical-path={} ideal-speedup={:.2}x  verdict: {}",
            maxl + 1,
            width,
            total,
            crit,
            if crit > 0 { total as f64 / crit as f64 } else { 1.0 },
            if worth { "PARALLELIZE (independent heavy pure work)" } else { "sequential (independent work too small to beat thread overhead)" }
        );
    }
    s
}

pub fn dot(m: &Module, fid: FuncId) -> String {
    let g = build(m, fid);
    let mut s = format!("digraph \"{}\" {{\n  rankdir=TB; node [shape=box,fontname=monospace,fontsize=10];\n", g.name);
    for b in &g.blocks {
        let _ = writeln!(s, "  subgraph cluster_b{} {{ label=\"b{}\";", b.block, b.block);
        for (i, n) in b.nodes.iter().enumerate() {
            let color = if n.effect {
                "lightpink"
            } else if n.cost >= FORK_COST {
                "lightgoldenrod"
            } else {
                "white"
            };
            let _ = writeln!(s, "    n{}_{} [label=\"{}\",style=filled,fillcolor={}];", b.block, i, n.label.replace('"', "'"), color);
        }
        for (i, n) in b.nodes.iter().enumerate() {
            for &d in &n.deps {
                let _ = writeln!(s, "    n{}_{} -> n{}_{}{};", b.block, d, b.block, i, if n.effect && b.nodes[d].effect { " [style=dashed]" } else { "" });
            }
        }
        s += "  }\n";
    }
    s += "}\n";
    s
}
