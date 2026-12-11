//! Deem runtime: values, IR interpreter, standard library, task-parallel execution.
//! Memory model: reference counting + value semantics (copy-on-write), no GC.
//! Value semantics rule out reference cycles, so RC never leaks.

pub mod fasttls;
pub mod bigint;
pub mod builtins;
pub mod interp;
pub mod json;
pub mod native;
pub mod text;
pub mod value;

pub use interp::{Interp, NativeEntry, Options, RtErr};
pub use value::Value;

/// Run a closure on a thread with a large stack (deep recursion in Deem
/// programs must not overflow the native stack).
pub fn with_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let _ = rayon::ThreadPoolBuilder::new().stack_size(64 << 20).build_global();
    std::thread::Builder::new().stack_size(1 << 30).spawn(f).expect("spawn").join().expect("interpreter thread panicked")
}
