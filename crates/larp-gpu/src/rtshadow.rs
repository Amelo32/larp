//! The RT local shadow atlas unpacked for the lighting shaders.
//!
//! With RT local shadows on, `CS_DenoiseShadowMaskPoissonDisc` stores each texel of
//! `g_CShadowMask_BankedFormat3ETargets[idx]` (R8) as `penumbra << 6 | round(sqrt(shadow) * 63)`,
//! for the next frame's trace to read as history, while the 240 `TL_PS_*` lighting shaders read
//! the atlas bound at t232 as `byte / 255`: blocky penumbras. After the frame's denoise
//! (`larp_hle::rt_local_shadows`, at the title's `CShadowMask_Denoise` epilogue) a compute pass of
//! ours, recorded into the title's open list, writes `round(((byte & 63) / 63)^2 * 255)` into
//! `g_CShadowMask_TraceResolveFormat3ETarget` (same size and format, not read again in the frame);
//! the title's bind of t232 is then handed that target in place of the packed one, only when this
//! pass recorded. Ported from PengVIn (`rt_shadow_unpack.rs`), after Hufflez's Linux build
//! (`rt_local_shadow_unpack.comp`).
//!
//! The pass refuses (and the bind keeps the title's packed atlas) rather than guess: a texture of
//! another shape or format, or a target with no defined layout, records nothing.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::barriers;
use crate::object::This;
use crate::resource::HostTexture;

const GROUP: u32 = 8;
const HEAPS: usize = 16;

const ROOT: &str = "RootConstants(num32BitConstants=2, b0), DescriptorTable(SRV(t0), UAV(u0))";

/// `(raw & 63) / 63`, squared, to 8 bits: Hufflez's float math (see [`unpacked`]).
const SOURCE: &str = r#"
cbuffer Size : register(b0) { uint2 size; };
#ifdef LARP_UNORM
Texture2D<float> packed : register(t0);
RWTexture2D<float> target : register(u0);
#else
Texture2D<uint> packed : register(t0);
RWTexture2D<uint> target : register(u0);
#endif
uint unpacked(uint raw) {
    float s = float(raw & 63u) * 0.0158730168;
    return uint(saturate(s * s) * 255.0 + 0.5);
}
[RootSignature(LARP_ROOT)]
[numthreads(8, 8, 1)]
void main(uint2 id : SV_DispatchThreadID) {
    if (any(id >= size)) return;
#ifdef LARP_UNORM
    target[id] = float(unpacked(uint(round(packed[id] * 255.0)))) / 255.0;
#else
    target[id] = unpacked(packed[id]);
#endif
}
"#;

/// The texel `raw` of the packed atlas unpacked, as the shader computes it.
pub fn unpacked(raw: u32) -> u32 {
    let s = (raw & 63) as f32 * 0.015_873_017_f32;
    ((s * s).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}

/// How the pass views the two textures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// R8_UINT views (an R8_UINT or R8_TYPELESS texture).
    Uint,
    /// R8_UNORM views (an R8_UNORM texture).
    Unorm,
}

impl Kind {
    fn of(format: DXGI_FORMAT) -> Option<Kind> {
        match format {
            DXGI_FORMAT_R8_UINT | DXGI_FORMAT_R8_TYPELESS => Some(Kind::Uint),
            DXGI_FORMAT_R8_UNORM => Some(Kind::Unorm),
            _ => None,
        }
    }

    fn view(self) -> DXGI_FORMAT {
        match self {
            Kind::Uint => DXGI_FORMAT_R8_UINT,
            Kind::Unorm => DXGI_FORMAT_R8_UNORM,
        }
    }
}

struct Pass {
    root: ID3D12RootSignature,
    uint: ID3D12PipelineState,
    unorm: ID3D12PipelineState,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

static MADE: OnceLock<Option<Pass>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// The pass once made; the first ask starts making it on a thread of its own (until then
/// nothing is recorded and the title's packed atlas stays bound).
fn pass() -> Option<&'static Pass> {
    if let Some(made) = MADE.get() {
        return made.as_ref();
    }
    if !STARTED.swap(true, Ordering::AcqRel) {
        let spawned = std::thread::Builder::new()
            .name("larp-rt-shadow-unpack-compile".into())
            .spawn(|| {
                let _ = MADE.set(make());
            });
        if spawned.is_err() {
            let _ = MADE.set(None);
        }
    }
    None
}

/// The pass's shader for `unorm` (R8_UNORM views) or R8_UINT ones, compiled.
fn compile(unorm: bool) -> windows::core::Result<Vec<u8>> {
    let source = format!("#define LARP_ROOT \"{ROOT}\"\n{}{SOURCE}", if unorm { "#define LARP_UNORM 1\n" } else { "" });
    crate::host::compile(&source, s!("main"), s!("cs_5_1"))
}

fn make() -> Option<Pass> {
    let device = &crate::host::host()?.device;
    let made = (|| -> windows::core::Result<Pass> {
        let (uint, unorm) = (compile(false)?, compile(true)?);
        // SAFETY: the code's own bytes, the root signature inside it; plain creations.
        unsafe {
            let root = device.CreateRootSignature::<ID3D12RootSignature>(0, &uint)?;
            let pso = |code: &[u8]| {
                let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                };
                device.CreateComputePipelineState::<ID3D12PipelineState>(&desc)
            };
            Ok(Pass { uint: pso(&uint)?, unorm: pso(&unorm)?, root })
        }
    })();
    match made {
        Ok(pass) => {
            tracing::info!("RT local shadows: the atlas unpack pass is made");
            Some(pass)
        }
        Err(e) => {
            tracing::warn!(error = %e, "RT local shadows: the atlas unpack pass was not made; the lighting keeps the packed atlas");
            None
        }
    }
}

/// Starts making the pass (RT local shadows are on), so it is ready by the first denoise.
pub fn prepare() {
    let _ = pass();
}

/// Says `why` once.
fn refused(why: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(why, "RT local shadows: the atlas unpack pass did not record (said once); the lighting keeps the packed atlas");
    }
}

/// Records the unpack of `packed` into `target` (the title's `ID3D12Resource`s) into the title's
/// open list `title_list`. Whether it recorded: only then may the bind hand out `target`.
pub fn unpack(title_list: usize, packed: usize, target: usize) -> bool {
    let Some(pass) = pass() else { return false };
    let (Some(src), Some(dst)) =
        (crate::resource::host_copy(packed as This), crate::resource::host_copy(target as This))
    else {
        refused("no host texture for the atlas or the target");
        return false;
    };
    let mut recorded = false;
    crate::list::with_state(title_list as This, |list, state| match record(list, pass, &src, &dst) {
        Ok(()) => {
            recorded = true;
            state.after_foreign(list);
        }
        Err(why) => refused(why),
    });
    recorded
}

static HEAP_LIST: std::sync::Mutex<Vec<ID3D12DescriptorHeap>> = std::sync::Mutex::new(Vec::new());
static NEXT_HEAP: AtomicUsize = AtomicUsize::new(0);

fn heap(device: &ID3D12Device) -> Result<ID3D12DescriptorHeap, &'static str> {
    let mut heaps = HEAP_LIST.lock().unwrap_or_else(|e| e.into_inner());
    while heaps.len() < HEAPS {
        // SAFETY: plain creation.
        let made = unsafe {
            device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        };
        heaps.push(made.map_err(|_| "no descriptor heap")?);
    }
    Ok(heaps[NEXT_HEAP.fetch_add(1, Ordering::Relaxed) % HEAPS].clone())
}

/// Checks the two textures and records the pass with each brought to its access and back.
fn record(
    list: &crate::host::HostList,
    pass: &Pass,
    src: &std::sync::Arc<HostTexture>,
    dst: &std::sync::Arc<HostTexture>,
) -> Result<(), &'static str> {
    // SAFETY: live textures held by the Arcs.
    let (sd, dd) = unsafe { (src.texture.GetDesc(), dst.texture.GetDesc()) };
    let plain = |d: &D3D12_RESOURCE_DESC| {
        d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && d.DepthOrArraySize == 1 && d.SampleDesc.Count == 1
    };
    if !plain(&sd) || !plain(&dd) || (sd.Width, sd.Height) != (dd.Width, dd.Height) {
        return Err("the atlas and the target are not two 2D textures of one size");
    }
    if dd.Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS != D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS {
        return Err("the target takes no unordered access");
    }
    let kind = match (Kind::of(sd.Format), Kind::of(dd.Format)) {
        (Some(a), Some(b)) if a == b => a,
        _ => return Err("the atlas and the target are not R8 textures of one kind"),
    };
    let size = [u32::try_from(sd.Width).map_err(|_| "atlas too wide")?, sd.Height];
    let device = &crate::host::host().ok_or("no host device")?.device;
    let heap = heap(device)?;
    barriers::flush(list);
    let src_layout = list.layout_now(src).ok_or("no layout for the atlas")?;
    let dst_layout = list.layout_now(dst).ok_or("no layout for the target")?;
    // The atlas holds this frame's denoise; a target with no defined layout would lose what we
    // write at the title's next barrier.
    if src_layout == barriers::LAYOUT_UNDEFINED || dst_layout == barriers::LAYOUT_UNDEFINED {
        return Err("the atlas or the target has no defined layout");
    }
    let [src_to, src_back] = barriers::around(&src.texture, barriers::WHOLE, src_layout, barriers::ACCESS_SHADER_RESOURCE);
    let [dst_to, dst_back] = barriers::around(&dst.texture, barriers::WHOLE, dst_layout, barriers::ACCESS_UNORDERED_ACCESS);
    let l = list.list();
    // SAFETY: an open list; views of live textures in a heap no frame in flight still reads
    // (taken in turn); the title sees both textures in their own layouts at both ends.
    unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let cpu = heap.GetCPUDescriptorHandleForHeapStart();
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: kind.view(),
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        device.CreateShaderResourceView(&src.texture, Some(&srv), cpu);
        let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: kind.view(),
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
        };
        device.CreateUnorderedAccessView(
            &dst.texture,
            None::<&ID3D12Resource>,
            Some(&uav),
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu.ptr + step },
        );
        list.mark_work();
        barriers::record_textures(l, &[src_to, dst_to]);
        l.SetDescriptorHeaps(&[Some(heap.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(match kind {
            Kind::Uint => &pass.uint,
            Kind::Unorm => &pass.unorm,
        });
        l.SetComputeRoot32BitConstants(0, 2, size.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, heap.GetGPUDescriptorHandleForHeapStart());
        l.Dispatch(size[0].div_ceil(GROUP), size[1].div_ceil(GROUP), 1);
        barriers::record_textures(l, &[src_back, dst_back]);
    }
    list.hold(Box::new(src.clone()));
    list.hold(Box::new(dst.clone()));
    list.keep(&heap);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(?size, ?kind, src_layout, dst_layout, "RT local shadows: first atlas unpacked; t232 reads the unpacked target");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader's math against Hufflez's: `s = (raw & 63) * 0.0158730168; uint(clamp(s*s) * 255 + 0.5)`,
    /// and its ends: no shadow bits gives 0, all six 255; the penumbra bits are ignored.
    #[test]
    fn the_unpack_squares_the_six_shadow_bits_and_ignores_the_penumbra() {
        assert_eq!(unpacked(0), 0);
        assert_eq!(unpacked(63), 255);
        for penumbra in 0..4 {
            for raw in 0..64 {
                assert_eq!(unpacked(penumbra << 6 | raw), unpacked(raw));
            }
        }
        // sqrt-encoded: half the six-bit range is a quarter of the light.
        assert_eq!(unpacked(32), ((32.0f32 / 63.0).powi(2) * 255.0 + 0.5) as u32);
        // Monotonic over the six bits.
        assert!((1..64).all(|r| unpacked(r) >= unpacked(r - 1)));
    }

    /// Both variants compile, with the root signature inside (no device needed).
    #[test]
    fn both_shader_variants_compile() {
        for unorm in [false, true] {
            let code = compile(unorm).unwrap_or_else(|e| panic!("unorm={unorm}: {e}"));
            assert!(code.starts_with(b"DXBC"), "unorm={unorm}");
        }
    }

    #[test]
    fn only_r8_textures_are_taken_and_viewed_as_their_kind() {
        assert_eq!(Kind::of(DXGI_FORMAT_R8_UINT), Some(Kind::Uint));
        assert_eq!(Kind::of(DXGI_FORMAT_R8_TYPELESS), Some(Kind::Uint));
        assert_eq!(Kind::of(DXGI_FORMAT_R8_UNORM), Some(Kind::Unorm));
        for other in [DXGI_FORMAT_R8_SNORM, DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R8G8_UINT, DXGI_FORMAT_R32_UINT] {
            assert_eq!(Kind::of(other), None, "{other:?}");
        }
        assert_eq!(Kind::Uint.view(), DXGI_FORMAT_R8_UINT);
        assert_eq!(Kind::Unorm.view(), DXGI_FORMAT_R8_UNORM);
    }
}
