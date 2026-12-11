//! `Text`: the immutable, reference-counted text of the language, in ONE allocation.
//!
//! `Arc<String>` costs two allocations per text (the `Arc` block and the `String` buffer) and
//! two pointer hops per read. `Text` is a thin pointer to a single block
//! `[refcount | len | cap | bytes..]`: one allocation, one hop, 8 bytes in a `Value`.
//! The copy-on-write append (`s += x` on a last-use value) grows the block in place when the
//! text is not shared, so repeated appends stay amortised O(1) as they were with `String`.

use std::alloc::{alloc, dealloc, handle_alloc_error, realloc, Layout};
use std::sync::atomic::{fence, AtomicUsize, Ordering};

#[repr(C)]
struct Hdr {
    rc: AtomicUsize,
    len: usize,
    cap: usize,
}

const HDR: usize = std::mem::size_of::<Hdr>();

pub struct Text(std::ptr::NonNull<Hdr>);

// SAFETY: the block is immutable while shared (rc > 1); the counter is atomic like `Arc`'s.
unsafe impl Send for Text {}
unsafe impl Sync for Text {}

#[inline]
fn layout(cap: usize) -> Layout {
    // SAFETY: HDR + cap cannot overflow isize for any text that fits in memory; align is a power of two.
    unsafe { Layout::from_size_align_unchecked(HDR + cap, 8) }
}

impl Text {
    /// A text with room for `cap` bytes, length 0.
    #[inline]
    fn with_cap(cap: usize) -> Text {
        // SAFETY: the layout has non-zero size; the header is initialised before use.
        unsafe {
            let p = alloc(layout(cap)) as *mut Hdr;
            if p.is_null() {
                handle_alloc_error(layout(cap));
            }
            p.write(Hdr { rc: AtomicUsize::new(1), len: 0, cap });
            Text(std::ptr::NonNull::new_unchecked(p))
        }
    }

    #[inline]
    fn hdr(&self) -> &Hdr {
        // SAFETY: the pointer is valid while a `Text` exists.
        unsafe { self.0.as_ref() }
    }

    #[inline]
    fn data(&self) -> *mut u8 {
        // SAFETY: the bytes follow the header in the same block.
        unsafe { (self.0.as_ptr() as *mut u8).add(HDR) }
    }

    #[inline]
    pub fn new(s: &str) -> Text {
        let t = Text::with_cap(s.len());
        // SAFETY: `t` owns `s.len()` bytes of room; nothing else sees it yet.
        unsafe {
            std::ptr::copy_nonoverlapping(s.as_ptr(), t.data(), s.len());
            (*t.0.as_ptr()).len = s.len();
        }
        t
    }

    /// A text of `len` bytes filled by `f` (which must write valid UTF-8 into the buffer).
    #[inline]
    pub fn build(len: usize, f: impl FnOnce(&mut [u8])) -> Text {
        let t = Text::with_cap(len);
        // SAFETY: `len` bytes of room, uniquely owned; the caller promises valid UTF-8.
        unsafe {
            f(std::slice::from_raw_parts_mut(t.data(), len));
            (*t.0.as_ptr()).len = len;
        }
        t
    }

    /// Decimal text of an int, without an intermediate `String`.
    #[inline]
    pub fn from_i64(v: i64) -> Text {
        let mut buf = [0u8; 20];
        let mut i = buf.len();
        let mut n = v.unsigned_abs();
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if v < 0 {
            i -= 1;
            buf[i] = b'-';
        }
        // SAFETY: ASCII digits and '-'.
        Text::new(unsafe { std::str::from_utf8_unchecked(&buf[i..]) })
    }

    /// The concatenation of two texts, in one allocation.
    #[inline]
    pub fn concat(a: &str, b: &str) -> Text {
        let t = Text::with_cap(a.len() + b.len());
        // SAFETY: room for both parts, uniquely owned.
        unsafe {
            std::ptr::copy_nonoverlapping(a.as_ptr(), t.data(), a.len());
            std::ptr::copy_nonoverlapping(b.as_ptr(), t.data().add(a.len()), b.len());
            (*t.0.as_ptr()).len = a.len() + b.len();
        }
        t
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        // SAFETY: `len` bytes of valid UTF-8 live at `data()`.
        unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(self.data(), self.hdr().len)) }
    }

    /// Append in place when this is the only reference (amortised growth); otherwise copy.
    pub fn push_str(&mut self, s: &str) {
        let len = self.hdr().len;
        let need = len + s.len();
        if self.hdr().rc.load(Ordering::Acquire) == 1 {
            if need > self.hdr().cap {
                let cap = need.max(self.hdr().cap * 2).max(16);
                // SAFETY: unique owner: the block can move; old layout is the stored capacity.
                unsafe {
                    let p = realloc(self.0.as_ptr() as *mut u8, layout(self.hdr().cap), HDR + cap) as *mut Hdr;
                    if p.is_null() {
                        handle_alloc_error(layout(cap));
                    }
                    (*p).cap = cap;
                    self.0 = std::ptr::NonNull::new_unchecked(p);
                }
            }
            // SAFETY: room for `s` after the current bytes; `s` cannot alias this unique block.
            unsafe {
                std::ptr::copy_nonoverlapping(s.as_ptr(), self.data().add(len), s.len());
                (*self.0.as_ptr()).len = need;
            }
        } else {
            let t = Text::with_cap(need.max(16));
            // SAFETY: fresh block with room for both parts.
            unsafe {
                std::ptr::copy_nonoverlapping(self.data(), t.data(), len);
                std::ptr::copy_nonoverlapping(s.as_ptr(), t.data().add(len), s.len());
                (*t.0.as_ptr()).len = need;
            }
            *self = t;
        }
    }
}

impl Clone for Text {
    #[inline]
    fn clone(&self) -> Text {
        self.hdr().rc.fetch_add(1, Ordering::Relaxed);
        Text(self.0)
    }
}

impl Drop for Text {
    #[inline]
    fn drop(&mut self) {
        if self.hdr().rc.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            // SAFETY: last reference; the layout is rebuilt from the stored capacity.
            unsafe { dealloc(self.0.as_ptr() as *mut u8, layout(self.hdr().cap)) }
        }
    }
}

impl std::ops::Deref for Text {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Text {
        Text::new(s)
    }
}
impl From<String> for Text {
    fn from(s: String) -> Text {
        Text::new(&s)
    }
}
impl From<&String> for Text {
    fn from(s: &String) -> Text {
        Text::new(s)
    }
}

impl PartialEq for Text {
    #[inline]
    fn eq(&self, o: &Text) -> bool {
        self.0 == o.0 || self.as_str() == o.as_str()
    }
}
impl Eq for Text {}
impl PartialOrd for Text {
    fn partial_cmp(&self, o: &Text) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Text {
    fn cmp(&self, o: &Text) -> std::cmp::Ordering {
        self.as_str().cmp(o.as_str())
    }
}
impl std::hash::Hash for Text {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.as_str().hash(h)
    }
}
impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}
impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::Text;
    #[test]
    fn text_basics() {
        let a = Text::new("héllo");
        let b = a.clone();
        assert_eq!(a, b);
        assert_eq!(&*a, "héllo");
        let mut c = a.clone();
        c.push_str(" world");
        assert_eq!(&*c, "héllo world");
        assert_eq!(&*a, "héllo");
        let mut d = Text::new("");
        for _ in 0..1000 {
            d.push_str("ab");
        }
        assert_eq!(d.len(), 2000);
        assert_eq!(&*Text::concat("x", "yz"), "xyz");
        assert_eq!(&*Text::build(3, |b| b.copy_from_slice(b"abc")), "abc");
    }

    #[test]
    fn text_from_i64() {
        for v in [0i64, 1, -1, 9, 10, -10, 123456789, i64::MAX, i64::MIN] {
            assert_eq!(&*Text::from_i64(v), v.to_string());
        }
    }
}
