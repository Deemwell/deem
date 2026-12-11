//! Minimal in-process code loader for the JIT: lays out compiled functions in
//! one executable region and patches their relocations. Only absolute 64-bit
//! relocations are needed because all calls are emitted as non-colocated
//! (`movabs reg, imm64; call reg`).

use crate::Target;
use cranelift_codegen::binemit::Reloc;
use std::collections::HashMap;

pub struct Rel {
    pub offset: u32,
    pub kind: Reloc,
    pub target: Target,
    pub addend: i64,
}

pub struct Unit {
    pub id: Target,
    pub code: Vec<u8>,
    pub relocs: Vec<Rel>,
}

pub struct ExecMem {
    ptr: *mut u8,
    #[allow(dead_code)]
    size: usize,
}

impl Drop for ExecMem {
    fn drop(&mut self) {
        unsafe { sys::free(self.ptr, self.size) };
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, protect: u32) -> *mut c_void;
        fn VirtualProtect(addr: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
        fn VirtualFree(addr: *mut c_void, size: usize, ty: u32) -> i32;
        fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, size: usize) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }
    pub unsafe fn alloc(size: usize) -> *mut u8 {
        VirtualAlloc(std::ptr::null_mut(), size, 0x3000, 0x04) as *mut u8
    }
    pub unsafe fn make_exec(p: *mut u8, size: usize) -> bool {
        let mut old = 0u32;
        let ok = VirtualProtect(p as *mut c_void, size, 0x20, &mut old) != 0;
        FlushInstructionCache(GetCurrentProcess(), p as *const c_void, size);
        ok
    }
    pub unsafe fn free(p: *mut u8, _size: usize) {
        VirtualFree(p as *mut c_void, 0, 0x8000);
    }
}

#[cfg(unix)]
mod sys {
    use std::ffi::c_void;
    extern "C" {
        fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut c_void;
        fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
        fn munmap(addr: *mut c_void, len: usize) -> i32;
    }
    pub unsafe fn alloc(size: usize) -> *mut u8 {
        // PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANON (Linux value)
        mmap(std::ptr::null_mut(), size, 3, 0x02 | 0x20, -1, 0) as *mut u8
    }
    pub unsafe fn make_exec(p: *mut u8, size: usize) -> bool {
        mprotect(p as *mut c_void, size, 5) == 0
    }
    pub unsafe fn free(p: *mut u8, size: usize) {
        munmap(p as *mut c_void, size);
    }
}

pub fn load(units: &[Unit], helpers: &[*const u8]) -> Result<(ExecMem, HashMap<Target, *const u8>), String> {
    let mut offsets = Vec::with_capacity(units.len());
    let mut size = 0usize;
    for u in units {
        size = (size + 15) & !15;
        offsets.push(size);
        size += u.code.len();
    }
    let size = ((size.max(1) + 4095) / 4096) * 4096;
    let base = unsafe { sys::alloc(size) };
    if base.is_null() {
        return Err("cannot allocate executable memory".into());
    }
    let mem = ExecMem { ptr: base, size };
    let mut addrs: HashMap<Target, *const u8> = HashMap::new();
    for (u, &off) in units.iter().zip(&offsets) {
        unsafe { std::ptr::copy_nonoverlapping(u.code.as_ptr(), base.add(off), u.code.len()) };
        addrs.insert(u.id, unsafe { base.add(off) } as *const u8);
    }
    for (u, &off) in units.iter().zip(&offsets) {
        for r in &u.relocs {
            let target = match r.target {
                Target::Helper(i) => helpers[i],
                t => *addrs.get(&t).ok_or_else(|| format!("unresolved call target {:?}", t))?,
            };
            let at = unsafe { base.add(off + r.offset as usize) };
            match r.kind {
                Reloc::Abs8 => unsafe { std::ptr::write_unaligned(at as *mut u64, (target as i64 + r.addend) as u64) },
                Reloc::X86CallPCRel4 | Reloc::X86PCRel4 => {
                    let pc = at as i64;
                    let rel = target as i64 + r.addend - pc;
                    if rel > i32::MAX as i64 || rel < i32::MIN as i64 {
                        return Err("relocation out of range".into());
                    }
                    unsafe { std::ptr::write_unaligned(at as *mut i32, rel as i32) };
                }
                k => return Err(format!("unsupported relocation kind {:?}", k)),
            }
        }
    }
    if !unsafe { sys::make_exec(base, size) } {
        return Err("cannot make JIT memory executable".into());
    }
    Ok((mem, addrs))
}
