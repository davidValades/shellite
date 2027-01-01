//! What other programs send us. A wrong number in a message must not take us down with the program that sent it.
use std::ffi::c_void;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, PAGE_READWRITE};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Copy what a message points to. `None` if nothing can be read there.
///
/// # Safety
/// Every pattern of bits must be a valid `T`.
pub unsafe fn peek<T: Copy>(address: isize) -> Option<T> {
    if address == 0 {
        return None;
    }
    let mut out = std::mem::MaybeUninit::<T>::uninit();
    // Windows does the reading, and only says so when it cannot.
    unsafe { ReadProcessMemory(GetCurrentProcess(), address as *const c_void, out.as_mut_ptr().cast(), size_of::<T>(), None) }.ok()?;
    Some(unsafe { out.assume_init() })
}

/// Shared memory by the number that a message gives for it, until this is dropped.
pub(crate) struct Shared {
    at: *mut c_void,
    len: usize,
}
impl Shared {
    /// Between processes it goes by the number of an atom, and inside of one by its address. Windows takes any number that
    /// is no atom for an address and reads from there, so an address has to be that of a block of ours.
    pub fn open(number: i64, pid: u32) -> Option<Self> {
        let own = match number {
            _ if pid == 0 => return None,
            0xC000..=0xFFFF => None,
            _ => Some(own_block(number as isize, pid)?),
        };
        let at = unsafe { (crate::tray::sh_shared()?.lock)(number as _, pid) };
        if at.is_null() {
            return None;
        }
        Some(Self { at, len: own.unwrap_or_else(|| room(at as usize)) })
    }
    pub fn at(&self) -> *mut c_void {
        self.at
    }
    pub fn size(&self) -> usize {
        self.len
    }
}
/// How much can be read and written from here on.
fn room(at: usize) -> usize {
    let mut i = MEMORY_BASIC_INFORMATION::default();
    let known = unsafe { VirtualQuery(Some(at as _), &mut i, size_of::<MEMORY_BASIC_INFORMATION>()) } != 0 && i.Protect == PAGE_READWRITE;
    if known {
        i.RegionSize.saturating_sub(at - i.BaseAddress as usize)
    } else {
        0
    }
}
/// The size of what this process has put into a block of its own. The head is not documented; it was read off one.
fn own_block(address: isize, pid: u32) -> Option<usize> {
    const MARK: u32 = 0xBAFF_1AFF;
    let head @ [len, ..] = unsafe { peek::<[u32; 4]>(address) }?;
    let len = len as usize;
    (pid == std::process::id() && head[1..] == [MARK, pid, pid] && len + size_of_val(&head) <= room(address as usize)).then_some(len)
}
impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(sh) = crate::tray::sh_shared() {
            let _ = unsafe { (sh.unlock)(self.at) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wrong_address_is_no_answer() {
        for a in [0, 1, 0x10, 0x1234, -1, isize::MAX, isize::MIN] {
            assert_eq!(unsafe { peek::<[u64; 3]>(a) }, None, "{a:#x}");
        }
        let there = [1u64, 2, 3];
        assert_eq!(unsafe { peek::<[u64; 3]>(there.as_ptr() as isize) }, Some(there));
    }
    #[test]
    fn a_wrong_number_is_no_shared_memory() {
        let me = std::process::id();
        for n in [0, -1, 1, 0x1234, 0xBFFF, 0xC000, 0xFFFF, 0x1_0000, i32::MAX as i64, i64::MAX] {
            assert!(Shared::open(n, me).is_none(), "{n:#x}");
        }
        assert!(Shared::open(0xC001, 0).is_none());
        // Good memory of ours that nobody shares: on the stack and on the heap, at the start of a block and inside.
        let heap = Box::new([0xABu8; 200]);
        for at in [&raw const me as i64, heap.as_ptr() as i64, heap.as_ptr() as i64 + 16] {
            assert!(Shared::open(at, me).is_none());
        }
    }
    #[test]
    fn what_this_process_shares_with_itself() {
        let (me, data) = (std::process::id(), [7u8; 48]);
        let sh = crate::tray::sh_shared().unwrap();
        let n = unsafe { (sh.alloc)(data.as_ptr().cast(), 48, me) } as i64;
        let s = Shared::open(n, me).unwrap();
        assert_eq!((s.size(), unsafe { *s.at().cast::<[u8; 48]>() }), (48, data));
        drop(s);
        assert!(Shared::open(n + 16, me).is_none() && Shared::open(n, me + 4).is_none());
        let _ = unsafe { (sh.free)(n as _, me) };
    }
}
