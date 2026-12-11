//! Array "views" for the LLVM path: the data pointer and length of an array are kept in Rust
//! locals instead of going through `Option<Rc<Vec<T>>>` on every access.
//!
//! A *web* is a set of array SSA values that hold the same array over time: values joined by
//! jumps (argument and block parameter) and by single-index `setpath`s whose root dies there
//! (`row[j] = x` updating in place). A web is used only when at most one member is live at any
//! point, so one pointer/length pair describes the current member. It is (re)loaded at every
//! *entry* (a member defined by anything but a joining `setpath`, or a function parameter).
//!
//! Webs with a `setpath` are *writable*: the entry takes `Rc::make_mut` once (the copy-on-write
//! the first write would do anyway), and no member may get a second owner while it lives (every
//! use either borrows the array or is its last use), so stores go straight through the pointer.

use deem_compiler::builtins::Builtin;
use deem_compiler::ir::{self, BinK, Op, PathElem, Term, UnK};
use deem_compiler::types::Type;
use std::collections::{HashMap, HashSet};

pub(crate) const NONE: usize = usize::MAX;

pub(crate) struct Webs {
    /// value -> web id (NONE: not in an active web)
    pub web: Vec<usize>,
    pub writable: Vec<bool>,
    pub elem: Vec<Type>,
    /// members whose definition (or function entry) loads the pointer
    pub entry: HashSet<ir::ValueId>,
    /// single-index `setpath`s that update a writable web in place (by destination)
    pub store: HashSet<ir::ValueId>,
}

fn find(p: &mut [usize], x: usize) -> usize {
    let mut r = x;
    while p[r] != r {
        r = p[r];
    }
    let mut y = x;
    while p[y] != r {
        let n = p[y];
        p[y] = r;
        y = n;
    }
    r
}

fn is_arr(f: &ir::Function, v: ir::ValueId) -> bool {
    matches!(f.value_types.get(v as usize), Some(Type::Array(_)))
}

pub(crate) fn edges(t: &Term) -> Vec<(u32, &[ir::ValueId])> {
    match t {
        Term::Jump(b, a) => vec![(*b, &a[..])],
        Term::Br(_, b, a, c, d) => vec![(*b, &a[..]), (*c, &d[..])],
        _ => vec![],
    }
}

/// A use of an array operand that only reads it (never creates another owner).
fn borrows(op: &Op, pos: usize) -> bool {
    use Builtin as B;
    match op {
        Op::Index(..) => pos == 0,
        Op::Bin(BinK::Eq | BinK::Ne | BinK::Ord(_), ..) => true,
        Op::Un(UnK::ToStr, _) => true,
        Op::CallB(b, _) => matches!(b, B::Len | B::Print | B::Sum | B::Find | B::Has | B::Contains | B::Join | B::Slice | B::Min | B::Max | B::Str | B::Map) && pos == 0 || matches!(b, B::Print),
        _ => false,
    }
}

pub(crate) fn webs(f: &ir::Function, live_in: &[HashSet<ir::ValueId>], live_out: &[HashSet<ir::ValueId>], skip: &HashSet<ir::ValueId>) -> Webs {
    let nv = f.value_types.len();
    let mut p: Vec<usize> = (0..nv).collect();
    let mut joins: HashSet<ir::ValueId> = HashSet::new();
    for b in &f.blocks {
        for i in &b.insts {
            if let Op::SetPath(r, path, _) = &i.op {
                if path.len() == 1 && is_arr(f, *r) && i.kill & 1 == 1 && matches!(path[0], PathElem::Index(_)) {
                    let (a, c) = (find(&mut p, *r as usize), find(&mut p, i.dst as usize));
                    p[a] = c;
                    joins.insert(i.dst);
                }
            }
        }
        for (t, args) in edges(&b.term) {
            for (&a, &q) in args.iter().zip(&f.blocks[t as usize].params) {
                if is_arr(f, a) && is_arr(f, q) {
                    let (x, y) = (find(&mut p, a as usize), find(&mut p, q as usize));
                    p[x] = y;
                }
            }
        }
    }
    let root: Vec<usize> = (0..nv).map(|v| find(&mut p, v)).collect();
    let mut bad = vec![false; nv];
    let mut has_set = vec![false; nv];
    let mut has_use = vec![false; nv];
    for v in 0..nv {
        if !is_arr(f, v as u32) || skip.contains(&(v as u32)) {
            bad[root[v]] = true;
        }
    }
    for &d in &joins {
        has_set[root[d as usize]] = true;
    }
    // at most one member of a web live at any point
    let check = |set: &mut dyn Iterator<Item = ir::ValueId>, bad: &mut Vec<bool>| {
        let mut seen: HashMap<usize, ir::ValueId> = HashMap::new();
        for v in set {
            if !is_arr(f, v) {
                continue;
            }
            let r = root[v as usize];
            if let Some(&o) = seen.get(&r) {
                if o != v {
                    bad[r] = true;
                }
            } else {
                seen.insert(r, v);
            }
        }
    };
    for (bi, b) in f.blocks.iter().enumerate() {
        for (t, args) in edges(&b.term) {
            let tb = &f.blocks[t as usize];
            let mut s: Vec<ir::ValueId> = live_in[t as usize].iter().copied().collect();
            s.extend(tb.params.iter().take(args.len()).copied());
            check(&mut s.into_iter(), &mut bad);
        }
        let mut live: HashSet<ir::ValueId> = live_out[bi].clone();
        live.extend(b.term.operands().into_iter().filter(|&x| is_arr(f, x)));
        check(&mut live.iter().copied(), &mut bad);
        for i in b.insts.iter().rev() {
            let mut after: Vec<ir::ValueId> = live.iter().copied().collect();
            after.extend(i.defs());
            check(&mut after.into_iter(), &mut bad);
            for d in i.defs() {
                live.remove(&d);
            }
            live.extend(i.op.operands().into_iter().filter(|&x| is_arr(f, x)));
            check(&mut live.iter().copied(), &mut bad);
            for (pos, o) in i.op.operands().into_iter().enumerate() {
                if !is_arr(f, o) {
                    continue;
                }
                let r = root[o as usize];
                match &i.op {
                    Op::Index(a, _) if *a == o && pos == 0 => has_use[r] = true,
                    Op::CallB(Builtin::Len, _) => has_use[r] = true,
                    _ => {}
                }
            }
        }
    }
    // writable webs: no member gets a second owner while it lives
    for b in &f.blocks {
        for i in &b.insts {
            let ops = i.op.operands();
            for (pos, &o) in ops.iter().enumerate() {
                if !is_arr(f, o) || !has_set[root[o as usize]] {
                    continue;
                }
                let joined = joins.contains(&i.dst) && pos == 0;
                let dies = pos < 64 && (i.kill >> pos) & 1 == 1;
                if !(joined || dies || borrows(&i.op, pos)) {
                    bad[root[o as usize]] = true;
                }
            }
        }
    }
    let mut id: HashMap<usize, usize> = HashMap::new();
    let mut web = vec![NONE; nv];
    let mut writable = Vec::new();
    let mut elem = Vec::new();
    for v in 0..nv {
        let r = root[v];
        if bad[r] || !(has_use[r] || has_set[r]) {
            continue;
        }
        let k = *id.entry(r).or_insert_with(|| {
            writable.push(has_set[r]);
            elem.push(match &f.value_types[v] {
                Type::Array(e) => (**e).clone(),
                _ => Type::Unit,
            });
            writable.len() - 1
        });
        web[v] = k;
    }
    let mut entry = HashSet::new();
    for &q in &f.params {
        if web[q as usize] != NONE {
            entry.insert(q);
        }
    }
    for b in &f.blocks {
        for i in &b.insts {
            for d in i.defs() {
                if web[d as usize] != NONE && !joins.contains(&d) {
                    entry.insert(d);
                }
            }
        }
    }
    let store = joins.into_iter().filter(|&d| web[d as usize] != NONE).collect();
    Webs { web, writable, elem, entry, store }
}

/// Runtime helpers appended to the generated program.
pub(crate) const RT: &str = r#"
// ---- array views (pointer + length kept in locals) ----
#[inline(always)]
fn ax_wprep<T: Clone>(a: &mut Option<Rc<Vec<T>>>) -> (*mut T, usize) {
    match a {
        Some(rc) => {
            let v = Rc::make_mut(rc);
            (v.as_mut_ptr(), v.len())
        }
        None => ax_trap(3),
    }
}
#[inline(always)]
fn ax_rprep<T>(a: &Option<Rc<Vec<T>>>) -> (*mut T, usize) {
    let v = ax_r(a);
    (v.as_ptr() as *mut T, v.len())
}
#[inline(always)]
fn ax_wat(n: usize, i: i64) -> usize {
    let j = if i < 0 { i + n as i64 } else { i };
    if (j as u64) >= (n as u64) {
        ax_trap(6)
    }
    j as usize
}
#[inline(always)]
unsafe fn ax_wget<T: Clone>(p: *mut T, n: usize, i: i64) -> T {
    (*p.add(ax_wat(n, i))).clone()
}
#[inline(always)]
unsafe fn ax_wput<T>(p: *mut T, n: usize, i: i64, x: T) {
    *p.add(ax_wat(n, i)) = x;
}
"#;
