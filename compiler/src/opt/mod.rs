//! Optimization engine. Every transformation is a separate module that can be
//! switched on/off (`--opt=+name,-name`, `-O0`, `-O1`, `-O2`). Analyses
//! (`effects`, `moves`) always run because the runtime depends on them.

pub mod cfg;
pub mod constfold;
pub mod cse;
pub mod dce;
pub mod effects;
pub mod ifconv;
pub mod inline;
pub mod licm;
pub mod memo;
pub mod moves;
pub mod schedule;
pub mod simplify;
pub mod strength;
pub mod unroll;
pub mod verify;

use crate::ir::Module;
use std::time::Instant;

pub const PASSES: &[(&str, &str)] = &[
    ("inline", "function inlining of small non-recursive callees"),
    ("constfold", "constant folding + propagation + branch folding"),
    ("strength", "strength reduction (x*2^k → shift, x%2^k → and, …)"),
    ("cse", "common subexpression elimination (dominator-scoped value numbering)"),
    ("licm", "loop-invariant code motion"),
    ("unroll", "full unrolling of small constant-trip-count loops"),
    ("ifconv", "small integer conditional updates become arithmetic (no data-dependent branch)"),
    ("dce", "dead code / dead block / dead parameter elimination"),
    ("simplify", "control-flow simplification: jump threading and block merging"),
    ("memo", "automatic memoization of pure tree-recursive functions (int/bool arguments)"),
    ("schedule", "dependency analysis + parallel scheduling of independent heavy pure calls"),
];

#[derive(Clone, Debug)]
pub struct OptConfig {
    pub enabled: Vec<String>,
    pub verify: bool,
}

impl OptConfig {
    pub fn level(l: u8) -> OptConfig {
        let enabled = match l {
            0 => vec![],
            1 => vec!["constfold", "dce"],
            _ => PASSES.iter().map(|p| p.0).collect(),
        };
        OptConfig { enabled: enabled.into_iter().map(String::from).collect(), verify: cfg!(debug_assertions) }
    }
    pub fn on(&self, p: &str) -> bool {
        self.enabled.iter().any(|x| x == p)
    }
    /// Apply a modifier like `+licm,-inline` or `none` / `all`.
    pub fn apply(&mut self, spec: &str) {
        for part in spec.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
            match part {
                "none" => self.enabled.clear(),
                "all" => self.enabled = PASSES.iter().map(|p| p.0.to_string()).collect(),
                p if p.starts_with('-') => self.enabled.retain(|x| x != &p[1..]),
                p => {
                    let n = p.trim_start_matches('+').to_string();
                    if !self.enabled.contains(&n) {
                        self.enabled.push(n)
                    }
                }
            }
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct PassStat {
    pub name: String,
    pub changes: usize,
    pub micros: u128,
    pub insts_after: usize,
}

#[derive(Default, Debug, Clone)]
pub struct Report {
    pub insts_before: usize,
    pub insts_after: usize,
    pub passes: Vec<PassStat>,
}

pub fn run(m: &mut Module, cfg: &OptConfig) -> Report {
    let mut rep = Report { insts_before: m.stats().2, ..Default::default() };
    effects::run(m);
    let order = ["inline", "constfold", "strength", "cse", "licm", "unroll", "constfold", "cse", "dce", "ifconv", "dce", "simplify", "memo", "schedule"];
    for name in order {
        if !cfg.on(name) {
            continue;
        }
        let t = Instant::now();
        let changes = match name {
            "inline" => inline::run(m),
            "constfold" => constfold::run(m),
            "strength" => strength::run(m),
            "cse" => cse::run(m),
            "licm" => licm::run(m),
            "unroll" => unroll::run(m),
            "ifconv" => ifconv::run(m),
            "simplify" => simplify::run(m),
            "dce" => dce::run(m),
            "memo" => {
                effects::run(m);
                memo::run(m)
            }
            "schedule" => {
                effects::run(m);
                schedule::run(m)
            }
            _ => 0,
        };
        if cfg.verify {
            if let Err(e) = verify::verify(m) {
                panic!("IR verification failed after pass `{}`: {}\n{}", name, e, m.print());
            }
        }
        rep.passes.push(PassStat { name: name.to_string(), changes, micros: t.elapsed().as_micros(), insts_after: m.stats().2 });
    }
    // Always: clean unreachable blocks so that analyses are precise, recompute effects, compute moves.
    dce::remove_unreachable(m);
    effects::run(m);
    moves::run(m);
    if cfg.verify {
        if let Err(e) = verify::verify(m) {
            panic!("IR verification failed after moves: {}\n{}", e, m.print());
        }
    }
    rep.insts_after = m.stats().2;
    rep
}
