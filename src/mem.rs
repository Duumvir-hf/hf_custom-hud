//! Small memory helpers: proving the game's own fields readable before the hook reads them.

use std::mem::{size_of, MaybeUninit};

use windows_sys::Win32::System::Memory::{
    VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS,
};

/// True when `size` bytes at `address` are committed, readable and guard-free.
pub(crate) fn readable(address: usize, size: usize) -> bool {
    if address < 0x1_0000 {
        return false;
    }
    let mut information = MaybeUninit::<MEMORY_BASIC_INFORMATION>::uninit();
    // SAFETY: VirtualQuery only inspects an address; the buffer is sized and aligned for the struct.
    let queried = unsafe {
        VirtualQuery(
            address as *const _,
            information.as_mut_ptr(),
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if queried != size_of::<MEMORY_BASIC_INFORMATION>() {
        return false;
    }
    // SAFETY: VirtualQuery returned a complete structure.
    let information = unsafe { information.assume_init() };
    if information.State != MEM_COMMIT
        || information.Protect == PAGE_NOACCESS
        || information.Protect & PAGE_GUARD != 0
    {
        return false;
    }
    let region_offset = address.saturating_sub(information.BaseAddress as usize);
    size <= information.RegionSize.saturating_sub(region_offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_null_or_tiny_address_is_never_readable() {
        assert!(!readable(0, 4));
        assert!(!readable(0x1000, 4));
    }
}
