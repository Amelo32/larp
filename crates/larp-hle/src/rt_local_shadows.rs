//! The lighting shaders read the RT local shadow atlas unpacked (blocky penumbras).
//!
//! With RT local shadows on (`g_CRtShadows_Enabled` != 0, `g_CShadowMask_TracePairingEnabled` == 0),
//! `CShadowMask_Denoise` (+0x142a430) leaves `g_CShadowMask_BankedFormat3ETargets[idx]` packed
//! (6-bit sqrt shadow, 2-bit penumbra) and `CShadowMask_BindGlobalResources` (+0x50d0960) binds it
//! to t232, which the 240 `TL_PS_*` lighting shaders read as `byte / 255`.
//!
//! - Unpack: the epilogue of `CShadowMask_Denoise` (+0x142bf50) calls a stub of ours; after the
//!   frame's last pass (bpl == `g_CRtShadows_SecondaryPassEnabled & 1`) with RT local shadows on it
//!   calls [`denoised`] with the gfx context (rsi), which has `larp_gpu::rtshadow` record its pass
//!   into the context's open list (+0x127c8): Banked[idx] -> `g_CShadowMask_TraceResolveFormat3ETarget`.
//!   The stub then runs the title's epilogue itself (it drops its own return address first).
//! - Bind: the t232 pick at +0x50d09ad (`cmovne r8, &Banked[idx]`, then three loads) calls a stub
//!   that does exactly the title's pick and loads, but keeps `r8 = &TraceResolve` when RT local
//!   shadows are on and the frame's pass recorded.
//! - With the secondary (hair / non-BVH) shadow pass on, PengVIn composites the two passes
//!   instead; that composite is not ported, so with it on nothing is recorded and the title's
//!   packed atlas stays bound (said once).
//!
//! Ported from PengVIn (`pengvin-loader/src/rt_local_shadows.rs`), after Hufflez's Linux build.
//! Every patched and read site is checked byte for byte first (retail build 1.0.2.1); any
//! difference installs nothing.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

/// A run of the title's code checked before anything is patched.
struct Site {
    at: usize,
    what: &'static str,
    bytes: &'static [u8],
}

/// `CShadowMask_Denoise` from its load of the target index to its `ret`.
const DENOISE_END: Site = Site {
    at: 0x142_bef3,
    what: "CShadowMask_Denoise's last transition and epilogue",
    bytes: &[
        0x8b, 0x05, 0x3f, 0x63, 0x91, 0x07, 0x48, 0x8d, 0x0d, 0x90, 0x61, 0x91, 0x07, 0x48, 0x8d, 0x04, 0xc1, 0xeb,
        0x07, 0x48, 0x8d, 0x05, 0xe3, 0x60, 0x91, 0x07, 0x48, 0x8b, 0x00, 0x4c, 0x8b, 0x40, 0x08, 0x41, 0x0f, 0xb7,
        0x48, 0x12, 0xff, 0xc9, 0x66, 0x3b, 0x0d, 0x96, 0x7b, 0x51, 0x09, 0x73, 0x2c, 0x0f, 0xb7, 0x48, 0x1c, 0x4c,
        0x8d, 0x4c, 0x24, 0x30, 0x31, 0xd2, 0x66, 0x41, 0x89, 0x49, 0x04, 0x48, 0x89, 0xf1, 0x8b, 0x40, 0x18, 0x41,
        0x89, 0x01, 0xc6, 0x86, 0xa4, 0x21, 0x01, 0x00, 0x01, 0x66, 0xc7, 0x44, 0x24, 0x20, 0x03, 0x01, 0xe8, 0xb0,
        0x0e, 0x99, 0x03, 0x90, 0x48, 0x83, 0xc4, 0x78, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e,
        0x41, 0x5f, 0xc3,
    ],
};
/// The epilogue the call replaces: `nop; add rsp,0x78; pop rbx,rbp,rdi,rsi,r12,r13,r14,r15; ret`.
const EPILOGUE_AT: usize = 0x142_bf50;
const EPILOGUE: [u8; 18] =
    [0x90, 0x48, 0x83, 0xc4, 0x78, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f, 0xc3];

/// `CShadowMask_BindGlobalResources` from its target index load to the t232 pick and the loads after it.
const BIND: Site = Site {
    at: 0x50d_096d,
    what: "CShadowMask_BindGlobalResources' pick of t232",
    bytes: &[
        0x8b, 0x05, 0xc5, 0x18, 0xc7, 0x03, 0x83, 0x3d, 0x26, 0x19, 0xc7, 0x03, 0x00, 0x89, 0xcb, 0x48, 0x8d, 0x0d,
        0x2d, 0x17, 0xc7, 0x03, 0x4c, 0x8d, 0x05, 0x96, 0x17, 0xc7, 0x03, 0x48, 0x8d, 0x15, 0xff, 0x16, 0xc7, 0x03,
        0x49, 0x8b, 0x3c, 0xc0, 0x4c, 0x8b, 0x3c, 0xc1, 0x48, 0x8d, 0x04, 0xc2, 0x4c, 0x8d, 0x05, 0x4c, 0x16, 0xc7,
        0x03, 0x65, 0x48, 0x8b, 0x14, 0x25, 0x58, 0x00, 0x00, 0x00, 0x4c, 0x0f, 0x45, 0xc0, 0x8b, 0x05, 0x75, 0x81,
        0xd3, 0x01, 0x4d, 0x8b, 0x30, 0x48, 0x8b, 0x04, 0xc2,
    ],
};
const PICK_AT: usize = 0x50d_09ad;
const PICK: [u8; 17] = [0x4c, 0x0f, 0x45, 0xc0, 0x8b, 0x05, 0x75, 0x81, 0xd3, 0x01, 0x4d, 0x8b, 0x30, 0x48, 0x8b, 0x04, 0xc2];

/// The write of `g_CRtShadows_Enabled` in `CRtBvhBuilder_ApplySystemSettings` (`mov [+0x8d59c29], cl`).
const ENABLED_WRITE: Site =
    Site { at: 0x5b2_8134, what: "the write of g_CRtShadows_Enabled", bytes: &[0x88, 0x0d, 0xef, 0x1a, 0x23, 0x03] };
/// A read of `g_CShadowMask_TracePairingEnabled` (`movzx eax, byte [+0x6b53208]`).
const PAIRING_READ: Site = Site {
    at: 0x142_b8d6,
    what: "a read of g_CShadowMask_TracePairingEnabled",
    bytes: &[0x0f, 0xb6, 0x05, 0x2b, 0x79, 0x72, 0x05],
};
/// `mov rdi,[rcx+0x127c8]; ...; call gfxCommandContext_Begin; mov rdi,[rsi+0x127c8]`: the gfx
/// context's open list sits at +0x127c8.
const OPEN_LIST: Site = Site {
    at: 0x003_2147,
    what: "a read of the gfx context's open list",
    bytes: &[
        0x48, 0x8b, 0xb9, 0xc8, 0x27, 0x01, 0x00, 0x48, 0x89, 0xd3, 0x48, 0x89, 0xce, 0x4c, 0x8d, 0xb1, 0x80, 0x27,
        0x01, 0x00, 0x48, 0x85, 0xff, 0x75, 0x0f, 0x4c, 0x89, 0xf1, 0xe8, 0xc8, 0x62, 0x15, 0x00, 0x48, 0x8b, 0xbe,
        0xc8, 0x27, 0x01, 0x00,
    ],
};

const SITES: [&Site; 5] = [&DENOISE_END, &BIND, &ENABLED_WRITE, &PAIRING_READ, &OPEN_LIST];

const RT_SHADOWS_ENABLED: usize = 0x8d5_9c29;
const TRACE_PAIRING: usize = 0x6b5_3208;
const TARGET_INDEX: usize = 0x8d4_2238;
const BANKED: usize = 0x8d4_2090;
const TRACE_RESOLVE: usize = 0x8d4_1ff0;
const CRT_TLS_INDEX: usize = 0x6e0_8b2c;
const CONTEXT_LIST: usize = 0x127c8;
const SECONDARY_PASS: usize = 0x8d7_aae0;

static BASE: AtomicUsize = AtomicUsize::new(0);
/// 1 while the frame's pass recorded: only then does the bind stub hand out the unpacked target.
static UNPACKED: AtomicU8 = AtomicU8::new(0);

/// `LARP_RT_LOCAL_SHADOW_UNPACK=0` leaves the lighting on the title's packed atlas.
fn enabled() -> bool {
    !std::env::var("LARP_RT_LOCAL_SHADOW_UNPACK").is_ok_and(|v| v.trim() == "0")
}

/// A `grcRenderTarget*` to its `ID3D12Resource*` (target +8: texture, texture +0x20: resource).
///
/// # Safety
/// `target` is null or one of the title's render targets.
unsafe fn resource(target: usize) -> usize {
    if target == 0 {
        return 0;
    }
    // SAFETY: the caller's promise; the title's objects.
    unsafe {
        let texture = *((target + 8) as *const usize);
        if texture == 0 { 0 } else { *((texture + 0x20) as *const usize) }
    }
}

/// Called by the epilogue stub after the frame's last denoise pass with RT local shadows on;
/// `context` is the gfx context.
extern "system" fn denoised(context: usize) {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: the title's globals and its gfx context, at the sites checked at install.
    let recorded = unsafe {
        let list = *((context + CONTEXT_LIST) as *const usize);
        let index = *((base + TARGET_INDEX) as *const u32) as usize;
        if *((base + SECONDARY_PASS) as *const u8) & 1 != 0 {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::info!("RT local shadows: the secondary (hair) shadow pass is on, whose composite is not ported; the lighting keeps the packed atlas");
            }
            false
        } else if list == 0 || index >= 2 {
            false
        } else {
            let packed = resource(*((base + BANKED + index * 8) as *const usize));
            let target = resource(*((base + TRACE_RESOLVE) as *const usize));
            packed != 0 && target != 0 && larp_gpu::rtshadow::unpack(list, packed, target)
        }
    };
    UNPACKED.store(u8::from(recorded), Ordering::Release);
}

/// A little assembler: bytes, and forward `rel8` jumps patched at their label.
#[derive(Default)]
struct Code {
    bytes: Vec<u8>,
    jumps: Vec<(usize, &'static str)>,
    labels: Vec<(usize, &'static str)>,
}

impl Code {
    fn put(&mut self, bytes: &[u8]) -> &mut Self {
        self.bytes.extend_from_slice(bytes);
        self
    }
    fn mov_rax(&mut self, value: u64) -> &mut Self {
        self.put(&[0x48, 0xb8]).put(&value.to_le_bytes())
    }
    /// `cmp byte [rax], 0`.
    fn cmp_rax_byte_zero(&mut self) -> &mut Self {
        self.put(&[0x80, 0x38, 0x00])
    }
    fn jump(&mut self, opcode: u8, to: &'static str) -> &mut Self {
        self.put(&[opcode, 0]);
        self.jumps.push((self.bytes.len() - 1, to));
        self
    }
    fn label(&mut self, name: &'static str) -> &mut Self {
        self.labels.push((self.bytes.len(), name));
        self
    }
    fn finish(mut self) -> Vec<u8> {
        for &(at, to) in &self.jumps {
            let (target, _) = *self.labels.iter().find(|(_, n)| *n == to).expect("a defined label");
            self.bytes[at] = i8::try_from(target as isize - (at as isize + 1)).expect("a short jump") as u8;
        }
        self.bytes
    }
}

const JE: u8 = 0x74;
const JNE: u8 = 0x75;

/// Called from the t232 pick with the title's ZF (DenoiseHistoryState != 0) live; returns behind
/// it having done the title's pick and its three loads.
fn bind_stub(enabled: u64, pairing: u64, unpacked: u64, tls_index: u64) -> Vec<u8> {
    let mut c = Code::default();
    c.put(&[0x4d, 0x89, 0xc6]) // mov r14, r8          (&TraceResolve)
        .put(&[0x4c, 0x0f, 0x45, 0xc0]) // cmovne r8, rax (the title's pick)
        .mov_rax(enabled)
        .cmp_rax_byte_zero()
        .jump(JE, "load")
        .mov_rax(pairing)
        .cmp_rax_byte_zero()
        .jump(JNE, "load")
        .mov_rax(unpacked)
        .cmp_rax_byte_zero()
        .jump(JE, "load")
        .put(&[0x4d, 0x89, 0xf0]) // mov r8, r14
        .label("load")
        .mov_rax(tls_index)
        .put(&[0x8b, 0x00]) // mov eax, [rax]
        .put(&[0x4d, 0x8b, 0x30]) // mov r14, [r8]
        .put(&[0x48, 0x8b, 0x04, 0xc2]) // mov rax, [rdx + rax*8]
        .put(&[0xc3]);
    c.finish()
}

/// Called (by `call`) from the denoise epilogue: rsp was 16-aligned there, so it is 8 off now;
/// bpl = the pass, rsi = the gfx context. Calls `hook` after the frame's last pass
/// (bpl == `*secondary & 1`) with RT local shadows on, then drops its own return address and runs
/// the title's epilogue, whose `ret` leaves `CShadowMask_Denoise`.
fn epilogue_stub(secondary: u64, enabled: u64, pairing: u64, hook: u64) -> Vec<u8> {
    let mut c = Code::default();
    c.put(&[0x50]) // push rax               (rsp 16-aligned again)
        .mov_rax(secondary)
        .put(&[0x0f, 0xb6, 0x00]) // movzx eax, byte [rax]
        .put(&[0x83, 0xe0, 0x01]) // and eax, 1
        .put(&[0x40, 0x38, 0xe8]) // cmp al, bpl
        .jump(JNE, "restore")
        .mov_rax(enabled)
        .cmp_rax_byte_zero()
        .jump(JE, "restore")
        .mov_rax(pairing)
        .cmp_rax_byte_zero()
        .jump(JNE, "restore")
        .put(&[0x48, 0x89, 0xf1]) // mov rcx, rsi
        .put(&[0x48, 0x83, 0xec, 0x20]) // sub rsp, 0x20 (shadow space; aligned at the call)
        .mov_rax(hook)
        .put(&[0xff, 0xd0]) // call rax
        .put(&[0x48, 0x83, 0xc4, 0x20]) // add rsp, 0x20
        .label("restore")
        .put(&[0x58]) // pop rax
        .put(&[0x48, 0x83, 0xc4, 0x08]) // add rsp, 8 (our return address)
        .put(&EPILOGUE[1..]);
    c.finish()
}

/// Whether the title's image holds `site`'s bytes.
///
/// # Safety
/// `base + site.at .. + site.bytes.len()` is mapped.
unsafe fn matches(base: usize, site: &Site) -> bool {
    // SAFETY: the caller's promise.
    unsafe { std::slice::from_raw_parts((base + site.at) as *const u8, site.bytes.len()) == site.bytes }
}

/// Installs both hooks; nothing when any site differs or the switch is off.
///
/// # Safety
/// `base` is the title's mapped image (retail build) and no thread runs its code yet.
pub unsafe fn install(base: usize) {
    if !enabled() {
        tracing::info!("RT local shadows: atlas unpack off (LARP_RT_LOCAL_SHADOW_UNPACK=0)");
        return;
    }
    for site in SITES {
        // SAFETY: the caller's promise; the sites lie in the image.
        if !unsafe { matches(base, site) } {
            tracing::warn!(at = format_args!("{:#x}", site.at), "RT local shadows: atlas unpack NOT installed, {} differs", site.what);
            return;
        }
    }
    BASE.store(base, Ordering::Release);
    let enabled = (base + RT_SHADOWS_ENABLED) as u64;
    let pairing = (base + TRACE_PAIRING) as u64;
    let epilogue = epilogue_stub((base + SECONDARY_PASS) as u64, enabled, pairing, denoised as *const () as u64);
    // SAFETY: the bytes checked above; nothing runs yet.
    if let Err(e) = unsafe { larp_loader::call_stub(base + EPILOGUE_AT, &EPILOGUE, &epilogue) } {
        tracing::warn!("RT local shadows: atlas unpack NOT installed (epilogue): {e}");
        return;
    }
    let bind = bind_stub(enabled, pairing, UNPACKED.as_ptr() as u64, (base + CRT_TLS_INDEX) as u64);
    // SAFETY: as above.
    match unsafe { larp_loader::call_stub(base + PICK_AT, &PICK, &bind) } {
        Ok(()) => {
            larp_gpu::rtshadow::prepare();
            tracing::info!("RT local shadows: atlas unpack hooks at +{EPILOGUE_AT:#x} (unpack) and +{PICK_AT:#x} (t232)");
        }
        // The epilogue hook alone only fills a target nothing reads (UNPACKED never reaches a bind).
        Err(e) => tracing::warn!("RT local shadows: t232 hook NOT installed: {e}; the unpack fills a target nothing reads"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patched_runs_are_inside_the_checked_ones() {
        let at = |site: &Site, rva: usize, bytes: &[u8]| {
            let from = rva - site.at;
            assert_eq!(&site.bytes[from..from + bytes.len()], bytes, "{}", site.what);
        };
        at(&DENOISE_END, EPILOGUE_AT, &EPILOGUE);
        at(&BIND, PICK_AT, &PICK);
        // The RIP-relative fields of the checked runs aim at the globals the hooks read.
        let aim = |site: &Site, insn: usize, field: usize, len: usize| {
            let disp = i32::from_le_bytes(site.bytes[insn + field..insn + field + 4].try_into().unwrap());
            (site.at + insn + len) as i64 + i64::from(disp)
        };
        assert_eq!(aim(&DENOISE_END, 0, 2, 6), TARGET_INDEX as i64);
        assert_eq!(aim(&DENOISE_END, 6, 3, 7), BANKED as i64);
        assert_eq!(aim(&DENOISE_END, 19, 3, 7), TRACE_RESOLVE as i64);
        assert_eq!(aim(&BIND, 48, 3, 7), TRACE_RESOLVE as i64);
        assert_eq!(aim(&BIND, 29, 3, 7), BANKED as i64);
        assert_eq!(aim(&BIND, 68, 2, 6), CRT_TLS_INDEX as i64);
        assert_eq!(aim(&ENABLED_WRITE, 0, 2, 6), RT_SHADOWS_ENABLED as i64);
        assert_eq!(aim(&PAIRING_READ, 0, 3, 7), TRACE_PAIRING as i64);
        // Both replaced runs fit the loader's call stub (five to nineteen bytes).
        assert!((5..=19).contains(&EPILOGUE.len()) && (5..=19).contains(&PICK.len()));
    }

    #[test]
    fn the_bind_stub_does_the_titles_pick_and_loads_and_swaps_only_behind_every_gate() {
        let code = bind_stub(0x1111, 0x2222, 0x3333, 0x4444);
        // Saves TraceResolve, then the title's own pick.
        assert_eq!(&code[..7], &[0x4d, 0x89, 0xc6, 0x4c, 0x0f, 0x45, 0xc0]);
        // Ends with the title's three loads (tls index through an absolute address) and a ret.
        assert_eq!(&code[code.len() - 10..], &[0x8b, 0x00, 0x4d, 0x8b, 0x30, 0x48, 0x8b, 0x04, 0xc2, 0xc3]);
        let load = code.len() - 20;
        assert_eq!(&code[load..load + 10], &[0x48, 0xb8, 0x44, 0x44, 0, 0, 0, 0, 0, 0]);
        // The swap (mov r8, r14) sits right before the loads, and every gate jumps past it.
        assert_eq!(&code[load - 3..load], &[0x4d, 0x89, 0xf0]);
        let gates = code
            .windows(2)
            .enumerate()
            .filter(|&(i, w)| (w[0] == JE || w[0] == JNE) && code[i.saturating_sub(3)..i] == [0x80, 0x38, 0x00])
            .inspect(|&(i, w)| assert_eq!(i + 2 + w[1] as usize, load, "jump at {i}"))
            .count();
        assert_eq!(gates, 3);
    }

    #[test]
    fn the_epilogue_stub_keeps_the_stack_aligned_and_ends_in_the_titles_epilogue() {
        let code = epilogue_stub(0x4444, 0x1111, 0x2222, 0x3333);
        // pop rax; add rsp, 8; then the title's epilogue without its leading nop.
        assert_eq!(&code[code.len() - 17..], &EPILOGUE[1..]);
        let restore = code.len() - 17 - 5;
        assert_eq!(&code[restore..restore + 5], &[0x58, 0x48, 0x83, 0xc4, 0x08]);
        // push rax; mov rax, secondary; movzx; and 1; cmp al, bpl; jne restore.
        assert_eq!(code[..3], [0x50, 0x48, 0xb8]);
        assert_eq!(code[11..20], [0x0f, 0xb6, 0x00, 0x83, 0xe0, 0x01, 0x40, 0x38, 0xe8]);
        assert_eq!(code[20], JNE);
        assert_eq!(22 + code[21] as usize, restore);
        for (i, w) in code.windows(2).enumerate() {
            if (w[0] == JE || w[0] == JNE) && code[i.saturating_sub(3)..i] == [0x80, 0x38, 0x00] {
                assert_eq!(i + 2 + w[1] as usize, restore, "jump at {i}");
            }
        }
        // Entered by call (rsp 8 off the epilogue's 16-aligned rsp): push (8) + shadow (0x20)
        // makes the hook's call aligned, and it is undone before the epilogue.
        assert_eq!((8 + 8 + 0x20) % 16, 0);
        let sub = code.windows(4).position(|w| w == [0x48, 0x83, 0xec, 0x20]).unwrap();
        let add = code.windows(4).position(|w| w == [0x48, 0x83, 0xc4, 0x20]).unwrap();
        assert!(sub < add && add + 4 == restore);
        // mov rcx, rsi (the gfx context) right before the shadow space.
        assert_eq!(&code[sub - 3..sub], &[0x48, 0x89, 0xf1]);
    }

    #[test]
    fn a_differing_image_installs_nothing() {
        let image = vec![0u8; 0x600_0000];
        // SAFETY: a plain buffer; every check fails on its zeros.
        unsafe { install(image.as_ptr() as usize) };
        assert_eq!(BASE.load(Ordering::Acquire), 0);
    }
}
