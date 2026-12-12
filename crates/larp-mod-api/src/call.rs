//! Calling script natives from a mod: the table the mod was started with,
//! raw calls by id, and the conversions between Rust values and the VM's
//! 8-byte cells (a [`Ref`] and a [`Vec3`] take two cells each; a vector is
//! x and y in the first cell, z in the second). The typed wrappers in
//! [`crate::natives`] are built on [`native!`](crate::native).

use std::sync::atomic::{AtomicPtr, Ordering};

use crate::abi::{self, NativeCall, Ref, Vec3};

/// The host's table: set by `guest::init` when the mod starts.
static RAW: AtomicPtr<abi::Api> = AtomicPtr::new(std::ptr::null_mut());

pub(crate) fn set_table(api: *const abi::Api) {
    RAW.store(api.cast_mut(), Ordering::Release);
}

pub(crate) fn raw(api: &abi::Api, hash: u64, args: &[u64]) -> Result<[u64; 16], i32> {
    if args.len() > 32 {
        return Err(abi::ERR_INVALID);
    }
    let mut call = NativeCall {
        arg_count: args.len() as u32,
        result_count: 16,
        ..Default::default()
    };
    call.args[..args.len()].copy_from_slice(args);
    // SAFETY: a host entry with one call context.
    match unsafe { (api.native_call)(hash, &mut call) } {
        abi::OK => Ok(call.results),
        e => Err(e),
    }
}

/// Calls native `hash` with raw cells (`Err(ERR_UNAVAILABLE)` before the mod
/// started, or for an id this build lacks; only from callbacks).
pub fn call_native(hash: u64, args: &[u64]) -> Result<[u64; 16], i32> {
    let table = RAW.load(Ordering::Acquire);
    // SAFETY: the host's table, alive while the mod is loaded.
    match unsafe { table.as_ref() } {
        Some(api) => raw(api, hash, args),
        None => Err(abi::ERR_UNAVAILABLE),
    }
}

/// A native argument.
pub trait Arg {
    fn push(self, cells: &mut Vec<u64>);
}

macro_rules! arg_int {
    ($($t:ty),*) => { $(impl Arg for $t { fn push(self, cells: &mut Vec<u64>) { cells.push(self as i64 as u64); } })* };
}
arg_int!(i32, u32, i64, u64, usize);

impl Arg for bool {
    fn push(self, cells: &mut Vec<u64>) {
        cells.push(u64::from(self));
    }
}

impl Arg for f32 {
    fn push(self, cells: &mut Vec<u64>) {
        cells.push(u64::from(self.to_bits()));
    }
}

impl Arg for Ref {
    fn push(self, cells: &mut Vec<u64>) {
        cells.extend([self.a, self.b]);
    }
}

impl Arg for Vec3 {
    fn push(self, cells: &mut Vec<u64>) {
        cells.extend([
            u64::from(self.x.to_bits()) | u64::from(self.y.to_bits()) << 32,
            u64::from(self.z.to_bits()),
        ]);
    }
}

/// A native result.
pub trait Ret: Sized {
    fn take(cells: &[u64; 16]) -> Self;
}

impl Ret for () {
    fn take(_: &[u64; 16]) -> Self {}
}

impl Ret for bool {
    fn take(c: &[u64; 16]) -> Self {
        c[0] & 0xff != 0
    }
}

impl Ret for i32 {
    fn take(c: &[u64; 16]) -> Self {
        c[0] as u32 as i32
    }
}

impl Ret for u32 {
    fn take(c: &[u64; 16]) -> Self {
        c[0] as u32
    }
}

impl Ret for u64 {
    fn take(c: &[u64; 16]) -> Self {
        c[0]
    }
}

impl Ret for f32 {
    fn take(c: &[u64; 16]) -> Self {
        f32::from_bits(c[0] as u32)
    }
}

impl Ret for Ref {
    fn take(c: &[u64; 16]) -> Self {
        Ref { a: c[0], b: c[1] }
    }
}

impl Ret for Vec3 {
    fn take(c: &[u64; 16]) -> Self {
        Vec3 {
            x: f32::from_bits(c[0] as u32),
            y: f32::from_bits((c[0] >> 32) as u32),
            z: f32::from_bits(c[1] as u32),
        }
    }
}

impl<const N: usize> Ret for [u64; N] {
    fn take(c: &[u64; 16]) -> Self {
        std::array::from_fn(|i| c[i])
    }
}

/// Calls native `id` with typed arguments: `native!(id, a, b) -> Result<R, i32>`.
#[macro_export]
macro_rules! native {
    ($id:expr $(, $arg:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut cells: Vec<u64> = Vec::new();
        $( $crate::call::Arg::push($arg, &mut cells); )*
        $crate::call::call_native($id, &cells).map(|r| $crate::call::Ret::take(&r))
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_results_take_the_vms_cells() {
        let mut cells = Vec::new();
        Ref { a: 1, b: 2 }.push(&mut cells);
        Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        }
        .push(&mut cells);
        true.push(&mut cells);
        (-1i32).push(&mut cells);
        1.5f32.push(&mut cells);
        assert_eq!(cells.len(), 7);
        assert_eq!(&cells[..2], &[1, 2]);
        assert_eq!(cells[2], 0x4000_0000_3f80_0000);
        assert_eq!(cells[3], 0x4040_0000);
        assert_eq!(cells[5], u64::MAX, "ints are sign-extended");
        let mut r = [0u64; 16];
        r[..2].copy_from_slice(&cells[2..4]);
        assert_eq!(
            Vec3::take(&r),
            Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0
            }
        );
        r[0] = 0x1_0000_0001;
        assert!(bool::take(&r));
        assert_eq!(i32::take(&r), 1);
    }

    #[test]
    fn natives_before_start_are_unavailable() {
        let r: Result<(), i32> = crate::native!(0x1234u64, 1i32);
        assert_eq!(r, Err(abi::ERR_UNAVAILABLE));
    }
}
