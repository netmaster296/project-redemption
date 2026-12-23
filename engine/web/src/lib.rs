//! Project Redemption — Phase E (#13a) WebAssembly (`wasm32-unknown-unknown`) Clean-Room Core.
//!
//! Compiles Project Redemption's pure-Rust format readers (`tsl-formats`: KEY/BIF, 2DA, SWG IFF)
//! and Tactical Savant d20 combat rules directly to WebAssembly with zero proprietary data bundled.
//! Browser clients mount the user's own local read-only KOTOR II folder via the File System Access
//! API / OPFS (`platform/web/index.html`) and invoke these ABI exports in-browser alongside WebGPU.

use std::alloc::{Layout, alloc, dealloc};
use std::slice;

const VERSION_BANNER: &str = "Project Redemption WebAssembly Core v0.1 (PR-SCL v1.0 | Wasm32 + WebGPU)";

/// Allocates a byte buffer inside Wasm linear memory for JS File System Access uploads.
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(len, 8) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `len > 0` and alignment 8 is valid.
    unsafe { alloc(layout) }
}

/// Frees a buffer previously allocated via [`pr_web_alloc`].
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 8) {
        // SAFETY: Matches `pr_web_alloc(len)` layout.
        unsafe { dealloc(ptr, layout) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pr_web_version_ptr() -> *const u8 {
    VERSION_BANNER.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn pr_web_version_len() -> usize {
    VERSION_BANNER.len()
}

/// Parses a user-supplied KOTOR II `chitin.key` buffer in Wasm memory and returns the exact
/// number of indexed resources (or `-1` if invalid).
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_inspect_key(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len < 64 {
        return -1;
    }
    // SAFETY: Caller passed a valid Wasm buffer of `len` bytes.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    match tsl_formats::key::parse(bytes) {
        Ok(k) => k.entries.len().min(i32::MAX as usize) as i32,
        Err(_) => -1,
    }
}

/// Parses a user-supplied KOTOR II `.2da` table buffer in Wasm memory and returns row count (or `-1`).
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_inspect_2da(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len < 10 {
        return -1;
    }
    // SAFETY: Caller passed a valid Wasm buffer of `len` bytes.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    match tsl_formats::twoda::TwoDA::parse(bytes) {
        Ok(t) => t.rows().min(i32::MAX as usize) as i32,
        Err(_) => -1,
    }
}

/// Parses a user-supplied SWG `FORM/IFF` buffer in Wasm memory and returns child chunk count (or `-1`).
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_inspect_iff(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len < 12 {
        return -1;
    }
    // SAFETY: Caller passed a valid Wasm buffer of `len` bytes.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    match tsl_formats::swg_tre::IffNode::parse(bytes) {
        Ok(node) => node.children.len().min(i32::MAX as usize) as i32,
        Err(_) => -1,
    }
}

/// Evaluates a KOTOR II + Tactical Savant (`PR_INT_COMBAT`) d20 attack check in WebAssembly:
/// returns `2` = Critical Hit, `1` = Hit, `0` = Miss / Glancing Deflect.
#[unsafe(no_mangle)]
pub extern "C" fn pr_web_d20_attack_check(
    bab: i32,
    attr_mod: i32,
    int_mod: i32,
    int_unlocked: i32,
    target_ac: i32,
    d20_roll: i32,
) -> i32 {
    let roll = d20_roll.clamp(1, 20);
    if roll == 1 {
        return 0;
    }
    let tactical = if int_unlocked != 0 { int_mod.max(0) } else { 0 };
    let total = roll + bab + attr_mod + tactical;
    if roll == 20 {
        return 2;
    }
    if total >= target_ac {
        if roll >= 19 { 2 } else { 1 }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_d20_and_iff_exports_work() {
        assert_eq!(pr_web_d20_attack_check(10, 3, 4, 1, 22, 6), 1); // 6+10+3+4 = 23 >= 22
        assert_eq!(pr_web_d20_attack_check(10, 3, 4, 0, 22, 6), 0); // 6+10+3 = 19 < 22
        assert_eq!(pr_web_d20_attack_check(10, 3, 4, 1, 30, 20), 2);
        assert_eq!(pr_web_d20_attack_check(20, 10, 10, 1, 5, 1), 0);

        let mut iff = Vec::new();
        iff.extend_from_slice(b"FORM");
        let leaf = b"DATA\x00\x00\x00\x04TEST";
        iff.extend_from_slice(&((4 + leaf.len()) as u32).to_be_bytes());
        iff.extend_from_slice(b"TEST");
        iff.extend_from_slice(leaf);
        assert_eq!(pr_web_inspect_iff(iff.as_ptr(), iff.len()), 1);
    }
}
