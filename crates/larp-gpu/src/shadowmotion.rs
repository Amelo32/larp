//! Frame generation's motion where a shadow moves over still ground (the
//! `fg_shadow_motion` option, [`ask`]) or a reflection over a surface (the
//! `fg_reflection_motion` option, [`ask_reflections`]); both off by default.
//!
//! The title's motion vectors are those of the surfaces: a car's shadow on
//! the road carries the road's motion, not the car's. Frame generation
//! moves each pixel by its vector, so in the pictures it makes the edge of
//! the shadow is carried with the road while the car goes on: the shadow
//! drags behind, doubles or smears. With the camera following the car it is
//! the same the other way round: the road's vectors are large, the car's
//! small, and the shadow is torn along the road.
//!
//! This pass gives such a pixel the vector of a neighbour whose motion
//! explains it: where the picture at the place the pixel's own vector
//! points to in the last frame differs from it by much
//! ([`MISMATCH`]), the vectors of pixels around it ([`RADII`], eight
//! directions each, sixteen from [`WIDE`] out) that move differently are
//! tried, and the one whose
//! place in the last frame matches it best is taken, if it matches well
//! ([`MATCH`]) and much better than its own ([`BETTER`]). A rigid shadow
//! goes with the car that casts it, so the car's vector explains its edges;
//! the ground inside the shadow and around it keeps its own, as does
//! anything its own vector explains. A person's shadow goes the same way
//! where their body or legs are among the pixels tried: a narrow caster is
//! why the farther rings try sixteen directions. A walking person's shadow
//! changes shape, so only its parts that move as a piece of the body does
//! match. The comparison is of 3x3 patches of
//! the log luminance smoothed over 5x5, 3 pixels apart, so a change of light
//! counts by its ratio and texture detail and noise below a few pixels
//! hardly: the colour compared is the one before Ray Reconstruction, where
//! ray-traced light is still noisy.
//!
//! A pick stands only where most of the 3x3 around it ([`AGREE`]) picked
//! the same move: noise makes lone picks that change from frame to frame,
//! and frame generation would warp each such pixel apart from its
//! neighbours, which flickers.
//!
//! Reflections are the same case: on a car the camera follows, the body's
//! vectors are near zero while the street slides across its paint, so
//! generated frames hold the reflection still and it jumps at each frame of
//! the title's. Where Ray Reconstruction's guides carry a reflection motion
//! (`crate::dlssrr`'s analytic `SpecularMvec`, where the reflected picture
//! was in the last frame), that vector is tried too, by the same test: it
//! is taken only where it explains the pixel much better than the
//! surface's own, so paint, badges and outlines keep the body's.
//!
//! Only frame generation's copy of the vectors (`crate::dlssfg`) is
//! changed: the title's own, which the upscaler and Ray Reconstruction
//! read, stay as they are. The last frame's luminance is kept in a texture
//! of ours (two, in turn); after a reset, a size change or a frame without
//! the pass the first frame only fills it.
//!
//! Runs where the upscaler answering the title is DLSS (its colour is
//! named; FSR's dispatch passes none yet) and the vectors are at the render
//! size, as the colour is. Root signature, pipelines and the shader-visible
//! heap are ours; the title's next draw or dispatch sets its own again
//! (`crate::draw::State::after_foreign`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::{HostList, transition};

/// Mean difference of the 3x3 patch, in log2 luminance (about a fifth
/// brighter or darker), above which a pixel's own vector is taken not to
/// explain it.
const MISMATCH: f32 = 0.3;
/// The most a neighbour's vector may leave of that difference.
const MATCH: f32 = 0.15;
/// A neighbour's vector is taken only if it leaves at most this part of
/// the pixel's own difference.
const BETTER: f32 = 0.5;
/// Render pixels: a neighbour moving by less than this against the pixel
/// moves with it.
const DIFFERENT: f32 = 1.0;
/// Render pixels from the pixel to the neighbours tried; the farthest
/// covers a low sun's shadow beside a car at 1080p render size.
const RADII: [f32; 5] = [3.0, 8.0, 20.0, 48.0, 112.0];
/// Render pixels: from this radius on, eight more directions are tried
/// between the eight, so a narrow caster (a person, a pole) beside a long
/// shadow falls between two tried pixels less often.
const WIDE: f32 = 20.0;
/// Of the 3x3 around a pixel, how many must have picked the same move for
/// its pick to stand (itself included).
const AGREE: u32 = 6;
/// Views of one frame in our heap: each of the three passes' four reads and
/// one write.
const VIEWS_PER_FRAME: u32 = 15;
/// The picks of the motion pass, for the resolve pass: vector and a flag.
const PICKED_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
/// Frames whose views may be in flight at once.
const FRAMES: u32 = 32;
const GROUP: u32 = 8;
/// Our luminance textures rest in this state between frames.
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const LUMA_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;

/// The root constants both passes read, as the HLSL's `Constants`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    width: u32,
    height: u32,
    /// The dispatch's motion vector scale: a vector times it is the move,
    /// in render pixels, from the pixel to its place in the last frame.
    scale: [f32; 2],
    /// Which candidates the motion pass tries: [`SHADOWS`], [`REFLECTIONS`].
    flags: u32,
    _pad: [u32; 3],
}
/// The neighbours' vectors (moving shadows).
const SHADOWS: u32 = 1;
/// The pixel's reflection motion (moving reflections).
const REFLECTIONS: u32 = 2;
const _: () = assert!(size_of::<Constants>() == 32);
const CONSTANTS: u32 = (size_of::<Constants>() / 4) as u32;

static ASKED: AtomicBool = AtomicBool::new(false);
static ASKED_REFLECTIONS: AtomicBool = AtomicBool::new(false);
static GIVEN_UP: OnceLock<String> = OnceLock::new();
// Since the last report.
static RAN: AtomicU64 = AtomicU64::new(0);
static FILLED: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// The menu's `fg_shadow_motion`: whether frame generation's vectors are
/// corrected where shadows move. Taken at the next frame's dispatch.
pub fn ask(on: bool) {
    ASKED.store(on, Relaxed);
}

/// The menu's `fg_reflection_motion`: whether frame generation's vectors
/// follow reflections where Ray Reconstruction gives their motion. Taken at
/// the next frame's dispatch.
pub fn ask_reflections(on: bool) {
    ASKED_REFLECTIONS.store(on, Relaxed);
}

/// Whether the pass is asked for (either option) and has not been given up.
pub(crate) fn wanted() -> bool {
    (ASKED.load(Relaxed) || ASKED_REFLECTIONS.load(Relaxed)) && GIVEN_UP.get().is_none()
}

/// The candidates the motion pass tries: the neighbours' where shadows are
/// asked for, the reflection motion where reflections are and the frame has
/// one.
fn flags(shadows: bool, reflections: bool, has_reflection_motion: bool) -> u32 {
    (if shadows { SHADOWS } else { 0 })
        | (if reflections && has_reflection_motion {
            REFLECTIONS
        } else {
            0
        })
}

/// For the settings menu: whether the moving-shadows option runs, or why not.
pub fn status() -> String {
    said_status(
        ASKED.load(Relaxed),
        "On: frame generation's motion follows moving shadows.",
    )
}

/// For the settings menu: whether the moving-reflections option runs, or why not.
pub fn reflections_status() -> String {
    let on = ASKED_REFLECTIONS.load(Relaxed);
    if on
        && GIVEN_UP.get().is_none()
        && crate::dlssfg::generated_each() != 0
        && !crate::dlssrr::wanted()
    {
        return "Waits for Ray Reconstruction with reflection motion (DLSS-RR).".to_owned();
    }
    said_status(
        on,
        "On: frame generation's motion follows reflections where Ray Reconstruction gives their motion.",
    )
}

fn said_status(asked: bool, on: &str) -> String {
    if let Some(why) = GIVEN_UP.get() {
        return format!("Given up: {why}.");
    }
    if !asked {
        return String::new();
    }
    if crate::dlssfg::generated_each() == 0 {
        return "Waits for frame generation.".to_owned();
    }
    on.to_owned()
}

/// The typed format of a motion vector texture of `format` the pass can
/// write: two channels of floats, which its shader stores.
pub(crate) fn writable(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match crate::dlssrr::mv_srv_format(format) {
        f @ (DXGI_FORMAT_R16G16_FLOAT | DXGI_FORMAT_R32G32_FLOAT) => Some(f),
        _ => None,
    }
}

/// Whether the luminance in our history can be compared with this frame's:
/// it was written at the title's last frame (`last`, against `now`), at
/// this size, and the dispatch asks for no reset.
fn history_holds(last: Option<u64>, now: u64, same_size: bool, reset: bool) -> bool {
    same_size && !reset && last.is_some_and(|l| l.checked_add(1) == Some(now))
}

fn give_up(why: String) {
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!(
            "frame generation: shadow motion given up: {why}; frame generation's motion vectors stay the title's (said once)"
        );
    }
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=8, b0), DescriptorTable(SRV(t0, numDescriptors=4), UAV(u0, numDescriptors=1)), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP)"
cbuffer Constants : register(b0) {
    uint width;
    uint height;
    float2 mv_scale;
    uint flags;
    uint3 pad;
};

#ifdef LUMA
// The colour's luminance, 5x5 box, as log2: a change of light counts by its
// ratio, and the noise of ray-traced light before Ray Reconstruction
// denoises it mostly averages out.
Texture2D<float4> color : register(t0);
RWTexture2D<float> luma_out : register(u0);

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    int2 last = int2(width - 1, height - 1);
    float sum = 0.0;
    [unroll] for (int dy = -2; dy <= 2; ++dy) {
        [unroll] for (int dx = -2; dx <= 2; ++dx) {
            int2 q = clamp(int2(id.xy) + int2(dx, dy), int2(0, 0), last);
            float3 c = color.Load(int3(q, 0)).rgb;
            c = all(isfinite(c)) ? max(c, 0.0) : float3(0.0, 0.0, 0.0);
            sum += dot(c, float3(0.2126, 0.7152, 0.0722));
        }
    }
    luma_out[id.xy] = log2(sum / 25.0 + 1e-4);
}
#elif defined(RESOLVE)
// The motion pass's picks, kept only where most of the 3x3 around the pixel
// picked the same move: a lone pick is noise, and frame generation would
// warp it apart from its neighbours.
Texture2D<float4> picked : register(t0);
RWTexture2D<float2> vectors_out : register(u0);

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    int2 p = int2(id.xy);
    float4 mine = picked.Load(int3(p, 0));
    if (mine.w < 0.5) {
        return;
    }
    float2 move = mine.xy * mv_scale;
    int2 last = int2(width - 1, height - 1);
    uint agree = 0;
    [unroll] for (int dy = -1; dy <= 1; ++dy) {
        [unroll] for (int dx = -1; dx <= 1; ++dx) {
            float4 other = picked.Load(int3(clamp(p + int2(dx, dy), int2(0, 0), last), 0));
            if (other.w >= 0.5 && distance(other.xy * mv_scale, move) < DIFFERENT) {
                ++agree;
            }
        }
    }
    if (agree >= AGREE) {
        vectors_out[p] = mine.xy;
    }
}
#else
Texture2D<float> luma_now : register(t0);
Texture2D<float> luma_last : register(t1);
Texture2D<float2> vectors : register(t2);
Texture2D<float2> reflections : register(t3);
// xy: the vector picked, w: 1 where one was (`RESOLVE` keeps it or not).
RWTexture2D<float4> picked_out : register(u0);
SamplerState linear_clamp : register(s0);

static const float2 DIRS[8] = {
    float2(1.0, 0.0), float2(0.7071, 0.7071), float2(0.0, 1.0), float2(-0.7071, 0.7071),
    float2(-1.0, 0.0), float2(-0.7071, -0.7071), float2(0.0, -1.0), float2(0.7071, -0.7071)
};
static const float2 DIRS_BETWEEN[8] = {
    float2(0.9239, 0.3827), float2(0.3827, 0.9239), float2(-0.3827, 0.9239), float2(-0.9239, 0.3827),
    float2(-0.9239, -0.3827), float2(-0.3827, -0.9239), float2(0.3827, -0.9239), float2(0.9239, -0.3827)
};
static const float RADII_HLSL[RADII_COUNT] = RADII_LIST;

bool inside(float2 at) {
    return all(at >= 0.0) && all(at < float2(width, height));
}

// Mean difference of the 3x3 patch (3 pixels apart) around p against the
// last frame's, each tap moved by `shift` render pixels.
float mismatch(int2 p, float2 shift) {
    int2 last = int2(width - 1, height - 1);
    float2 size = float2(width, height);
    float sum = 0.0;
    [unroll] for (int dy = -1; dy <= 1; ++dy) {
        [unroll] for (int dx = -1; dx <= 1; ++dx) {
            int2 q = clamp(p + int2(dx, dy) * 3, int2(0, 0), last);
            float then = luma_last.SampleLevel(linear_clamp, (float2(q) + 0.5 + shift) / size, 0.0);
            sum += abs(luma_now.Load(int3(q, 0)) - then);
        }
    }
    return sum / 9.0;
}

// `raw` (a vector in the title's encoding) as the best so far, where it
// moves differently from the pixel's own and matches better.
void try_vector(int2 p, float2 own, float2 raw, inout float best, inout float2 best_raw) {
    float2 move = raw * mv_scale;
    if (!all(isfinite(move)) || distance(move, own) < DIFFERENT || !inside(float2(p) + 0.5 + move)) {
        return;
    }
    float m = mismatch(p, move);
    if (m < best) {
        best = m;
        best_raw = raw;
    }
}

// The neighbour at `dir` times `radius` from p, tried where it is on the picture.
void try_neighbour(int2 p, float2 own, float2 dir, float radius, inout float best, inout float2 best_raw) {
    int2 q = p + int2(round(dir * radius));
    if (any(q < 0) || any(q >= int2(width, height))) {
        return;
    }
    try_vector(p, own, vectors.Load(int3(q, 0)), best, best_raw);
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) {
        return;
    }
    int2 p = int2(id.xy);
    picked_out[p] = float4(0.0, 0.0, 0.0, 0.0);
    float2 centre = float2(p) + 0.5;
    float2 own_raw = vectors.Load(int3(p, 0));
    float2 own = own_raw * mv_scale;
    if (!all(isfinite(own)) || !inside(centre + own)) {
        return;
    }
    float own_mismatch = mismatch(p, own);
    if (own_mismatch < MISMATCH) {
        return;
    }
    float best = own_mismatch;
    float2 best_raw = own_raw;
    if ((flags & REFLECTIONS_FLAG) != 0u) {
        try_vector(p, own, reflections.Load(int3(p, 0)), best, best_raw);
    }
    if ((flags & SHADOWS_FLAG) != 0u) {
        [loop] for (uint r = 0; r < RADII_COUNT; ++r) {
            float radius = RADII_HLSL[r];
            [unroll] for (uint d = 0; d < 8; ++d) {
                try_neighbour(p, own, DIRS[d], radius, best, best_raw);
            }
            if (radius >= WIDE) {
                [unroll] for (uint e = 0; e < 8; ++e) {
                    try_neighbour(p, own, DIRS_BETWEEN[e], radius, best, best_raw);
                }
            }
        }
    }
    if (best < MATCH && best < own_mismatch * BETTER) {
        picked_out[p] = float4(best_raw, 0.0, 1.0);
    }
}
#endif
"#;

/// The three passes, in their order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Variant {
    /// The colour's smoothed log luminance.
    Luma,
    /// Each pixel's pick of a better vector.
    Motion,
    /// The picks that most of their neighbours share, into frame generation's vectors.
    Resolve,
}

/// The source of one pass.
fn source(variant: Variant) -> String {
    let radii = RADII
        .iter()
        .map(|r| format!("{r:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{}#define MISMATCH {MISMATCH:?}\n#define MATCH {MATCH:?}\n#define BETTER {BETTER:?}\n#define DIFFERENT {DIFFERENT:?}\n#define WIDE {WIDE:?}\n#define AGREE {AGREE}u\n#define RADII_COUNT {}\n#define RADII_LIST {{ {radii} }}\n#define SHADOWS_FLAG {SHADOWS}u\n#define REFLECTIONS_FLAG {REFLECTIONS}u\n{SOURCE}",
        match variant {
            Variant::Luma => "#define LUMA 1\n",
            Variant::Motion => "",
            Variant::Resolve => "#define RESOLVE 1\n",
        },
        RADII.len(),
    )
}

struct Pass {
    root: ID3D12RootSignature,
    luma: ID3D12PipelineState,
    motion: ID3D12PipelineState,
    resolve: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| Pass::new(device).map_err(give_up).ok())
        .as_ref()
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        use windows::core::s;
        let luma = crate::host::compile(&source(Variant::Luma), s!("main"), s!("cs_5_1"))
            .map_err(|e| format!("its luminance shader ({e})"))?;
        let motion = crate::host::compile(&source(Variant::Motion), s!("main"), s!("cs_5_1"))
            .map_err(|e| format!("its motion shader ({e})"))?;
        let resolve = crate::host::compile(&source(Variant::Resolve), s!("main"), s!("cs_5_1"))
            .map_err(|e| format!("its resolve shader ({e})"))?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: compiled blobs that carry the same `[RootSignature(RS)]`;
        // the descriptions point at live code and root signature through
        // each call; plain heap creation and queries.
        unsafe {
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, &luma)
                .map_err(|e| format!("its root signature ({e})"))?;
            let pipeline = |code: &[u8]| {
                device.CreateComputePipelineState::<ID3D12PipelineState>(
                    &D3D12_COMPUTE_PIPELINE_STATE_DESC {
                        pRootSignature: std::mem::transmute_copy(&root),
                        CS: D3D12_SHADER_BYTECODE {
                            pShaderBytecode: code.as_ptr().cast(),
                            BytecodeLength: code.len(),
                        },
                        ..Default::default()
                    },
                )
            };
            let luma = pipeline(&luma).map_err(|e| format!("its luminance pipeline ({e})"))?;
            let motion = pipeline(&motion).map_err(|e| format!("its motion pipeline ({e})"))?;
            let resolve = pipeline(&resolve).map_err(|e| format!("its resolve pipeline ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEWS_PER_FRAME * FRAMES,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its descriptor heap ({e})"))?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                root,
                luma,
                motion,
                resolve,
            })
        }
    }
}

/// The luminance of the last frame and this one: textures of the render
/// size, written in turn; and this frame's picks.
struct History {
    size: [u32; 2],
    textures: [ID3D12Resource; 2],
    picked: ID3D12Resource,
    /// The texture this frame writes.
    write: usize,
    /// The title's frame that last wrote one.
    last: Option<u64>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for History {}

static HISTORY: Mutex<Option<History>> = Mutex::new(None);

/// Ours for `size`: the textures there are if they have it, else new ones
/// (and no last frame).
fn history(slot: &mut Option<History>, size: [u32; 2]) -> Option<&mut History> {
    if slot.as_ref().is_none_or(|h| h.size != size) {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Alignment: 0,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: LUMA_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        };
        let picked_desc = D3D12_RESOURCE_DESC {
            Format: PICKED_FORMAT,
            ..desc
        };
        let made = crate::dlssfg::texture(&desc, REST)
            .zip(crate::dlssfg::texture(&desc, REST))
            .zip(crate::dlssfg::texture(&picked_desc, REST));
        let Some(((a, b), picked)) = made else {
            give_up(format!("its luminance textures ({}x{})", size[0], size[1]));
            return None;
        };
        tracing::info!(
            size = format_args!("{}x{}", size[0], size[1]),
            "frame generation: shadow motion's luminance textures made"
        );
        *slot = Some(History {
            size,
            textures: [a, b],
            picked,
            write: 0,
            last: None,
        });
    }
    slot.as_mut()
}

/// Records the pass into `list`, where the title's upscaler dispatch `d`
/// stands, after its vectors were copied into `copy` (frame generation's,
/// made writable through [`writable`]'s format): `copy` gets a moving
/// shadow's motion where the module comment says.
pub(crate) fn record(
    list: &HostList,
    state: &mut crate::draw::State,
    d: &crate::dlssfg::Dispatched,
    copy: &ID3D12Resource,
) {
    if d.color.is_null() || d.vectors_at_output || d.render[0] == 0 || d.render[1] == 0 {
        SKIPPED.fetch_add(1, Relaxed);
        return;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    let Some(pass) = pass(&host.device) else {
        return;
    };
    let (Some(color), Some(vectors)) = (
        crate::dlss::input_resource(list, d.color),
        crate::dlss::input_resource(list, d.vectors),
    ) else {
        SKIPPED.fetch_add(1, Relaxed);
        return;
    };
    // SAFETY: live resources.
    let (color_desc, vectors_desc) = unsafe { (color.GetDesc(), vectors.GetDesc()) };
    let color_format = color_desc.Format;
    if crate::rr::typeless(color_format.0 as u32) {
        give_up(format!(
            "the title's colour has a typeless format ({})",
            color_format.0
        ));
        return;
    }
    let Some(vectors_format) = writable(vectors_desc.Format) else {
        give_up(format!(
            "the title's motion vectors have a format the pass cannot write ({})",
            vectors_desc.Format.0
        ));
        return;
    };
    let now = crate::frame::current();
    let mut slot = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let Some(h) = history(&mut slot, d.render) else {
        return;
    };
    let reflection = d.reflection_vectors.as_ref().filter(|r| {
        // SAFETY: a live resource.
        let desc = unsafe { r.GetDesc() };
        (desc.Width, desc.Height) == (u64::from(d.render[0]), d.render[1])
            && writable(desc.Format).is_some()
    });
    let flags = flags(
        ASKED.load(Relaxed),
        ASKED_REFLECTIONS.load(Relaxed),
        reflection.is_some(),
    );
    let compare = history_holds(h.last, now, true, d.reset) && flags != 0;
    let (write, read) = (&h.textures[h.write], &h.textures[1 - h.write]);
    list.keep(write);
    list.keep(read);
    list.keep(&h.picked);
    let picked = &h.picked;
    if let Some(r) = reflection {
        list.keep(r);
    }

    let frame = pass.next.fetch_add(1, Relaxed) % FRAMES;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: pass.cpu + ((frame * VIEWS_PER_FRAME + at) * pass.step) as usize,
    };
    let gpu = |at: u32| D3D12_GPU_DESCRIPTOR_HANDLE {
        ptr: pass.gpu + u64::from((frame * VIEWS_PER_FRAME + at) * pass.step),
    };
    let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
                ..Default::default()
            },
        },
    };
    let uav = |format: DXGI_FORMAT| D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV {
                MipSlice: 0,
                PlaneSlice: 0,
            },
        },
    };
    let constants = Constants {
        width: d.render[0],
        height: d.render[1],
        scale: d.vectors_scale,
        flags,
        _pad: [0; 3],
    };
    let groups = [d.render[0].div_ceil(GROUP), d.render[1].div_ceil(GROUP)];
    crate::cardzones::own(list, "layer: frame generation's shadow motion");
    #[cfg(feature = "diagnostics")]
    list.note_op(|| {
        "frame generation's shadow motion (ours): luminance kept, moving shadows' vectors set"
            .to_owned()
    });
    let l = &list.list;
    // SAFETY: an open list; slots of our heap, which a frame reuses only
    // FRAMES frames later; the title's colour and vectors, live through the
    // list and in the shader-read state `input_resource` asked for; our
    // textures and frame generation's copy, which the list keeps, each
    // taken from its state of rest to the one its use needs and back; our
    // heap, root signature and pipelines, live as long as the process;
    // constants of the root signature's count.
    unsafe {
        host.device
            .CreateShaderResourceView(color, Some(&srv(color_format)), cpu(0));
        crate::shows::wrote(
            cpu(0),
            Some(color),
            "as shadow motion's view of the title's colour",
        );
        host.device.CreateShaderResourceView(
            None::<&ID3D12Resource>,
            Some(&srv(LUMA_FORMAT)),
            cpu(1),
        );
        crate::shows::wrote(cpu(1), None, "as shadow motion's unused view");
        host.device.CreateShaderResourceView(
            None::<&ID3D12Resource>,
            Some(&srv(vectors_format)),
            cpu(2),
        );
        crate::shows::wrote(cpu(2), None, "as shadow motion's unused view");
        host.device.CreateShaderResourceView(
            None::<&ID3D12Resource>,
            Some(&srv(vectors_format)),
            cpu(3),
        );
        crate::shows::wrote(cpu(3), None, "as shadow motion's unused view");
        host.device.CreateUnorderedAccessView(
            write,
            None::<&ID3D12Resource>,
            Some(&uav(LUMA_FORMAT)),
            cpu(4),
        );
        crate::shows::wrote(
            cpu(4),
            Some(write),
            "as shadow motion's view of this frame's luminance",
        );
        l.ResourceBarrier(&[transition(
            write,
            REST,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, CONSTANTS, (&raw const constants).cast(), 0);
        l.SetPipelineState(&pass.luma);
        l.SetComputeRootDescriptorTable(1, gpu(0));
        l.Dispatch(groups[0], groups[1], 1);
        l.ResourceBarrier(&[transition(
            write,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            REST,
        )]);
        if compare {
            host.device
                .CreateShaderResourceView(write, Some(&srv(LUMA_FORMAT)), cpu(5));
            crate::shows::wrote(
                cpu(5),
                Some(write),
                "as shadow motion's view of this frame's luminance",
            );
            host.device
                .CreateShaderResourceView(read, Some(&srv(LUMA_FORMAT)), cpu(6));
            crate::shows::wrote(
                cpu(6),
                Some(read),
                "as shadow motion's view of the last frame's luminance",
            );
            host.device
                .CreateShaderResourceView(vectors, Some(&srv(vectors_format)), cpu(7));
            crate::shows::wrote(
                cpu(7),
                Some(vectors),
                "as shadow motion's view of the title's motion vectors",
            );
            // Ray Reconstruction's texture rests shader-readable (`crate::dlssrr`).
            let reflection_format = reflection
                .and_then(|r| writable(r.GetDesc().Format))
                .unwrap_or(vectors_format);
            host.device
                .CreateShaderResourceView(reflection, Some(&srv(reflection_format)), cpu(8));
            crate::shows::wrote(
                cpu(8),
                reflection,
                "as shadow motion's view of Ray Reconstruction's reflection motion",
            );
            host.device.CreateUnorderedAccessView(
                picked,
                None::<&ID3D12Resource>,
                Some(&uav(PICKED_FORMAT)),
                cpu(9),
            );
            crate::shows::wrote(cpu(9), Some(picked), "as shadow motion's view of its picks");
            l.ResourceBarrier(&[transition(
                picked,
                REST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            l.SetPipelineState(&pass.motion);
            l.SetComputeRootDescriptorTable(1, gpu(5));
            l.Dispatch(groups[0], groups[1], 1);
            l.ResourceBarrier(&[transition(
                picked,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                REST,
            )]);

            host.device
                .CreateShaderResourceView(picked, Some(&srv(PICKED_FORMAT)), cpu(10));
            crate::shows::wrote(
                cpu(10),
                Some(picked),
                "as shadow motion's view of its picks",
            );
            for at in 11..14 {
                host.device.CreateShaderResourceView(
                    None::<&ID3D12Resource>,
                    Some(&srv(LUMA_FORMAT)),
                    cpu(at),
                );
                crate::shows::wrote(cpu(at), None, "as shadow motion's unused view");
            }
            host.device.CreateUnorderedAccessView(
                copy,
                None::<&ID3D12Resource>,
                Some(&uav(vectors_format)),
                cpu(14),
            );
            crate::shows::wrote(
                cpu(14),
                Some(copy),
                "as shadow motion's view of frame generation's motion vectors",
            );
            l.ResourceBarrier(&[transition(
                copy,
                crate::dlssfg::INPUT_REST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            l.SetPipelineState(&pass.resolve);
            l.SetComputeRootDescriptorTable(1, gpu(10));
            l.Dispatch(groups[0], groups[1], 1);
            l.ResourceBarrier(&[transition(
                copy,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                crate::dlssfg::INPUT_REST,
            )]);
        }
    }
    h.write = 1 - h.write;
    h.last = Some(now);
    drop(slot);
    state.after_foreign(list);
    if compare {
        RAN.fetch_add(1, Relaxed);
    } else {
        FILLED.fetch_add(1, Relaxed);
    }
}

/// The report's line (diagnostics builds): what ran since the last; none
/// while the pass is off.
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    if !ASKED.load(Relaxed) {
        return;
    }
    tracing::debug!(
        "  frame generation's shadow motion per frame of the title: {:.2} passes, {:.2} that only kept the luminance \
         (first frame, reset or size change), {:.2} skipped (no colour, or vectors at the output size){}",
        RAN.swap(0, Relaxed) as f64 / frames,
        FILLED.swap(0, Relaxed) as f64 / frames,
        SKIPPED.swap(0, Relaxed) as f64 / frames,
        GIVEN_UP
            .get()
            .map_or(String::new(), |why| format!("; given up: {why}")),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pass_compiles_under_fxc() {
        for variant in [Variant::Luma, Variant::Motion, Variant::Resolve] {
            let code = crate::host::compile(
                &source(variant),
                windows::core::s!("main"),
                windows::core::s!("cs_5_1"),
            );
            assert!(
                code.is_ok_and(|c| !c.is_empty()),
                "the {variant:?} pass must compile under FXC cs_5_1"
            );
        }
    }

    #[test]
    fn a_pick_stands_only_where_most_of_its_neighbours_agree() {
        // More than half of the 3x3, the pixel itself included.
        assert!(AGREE > 9 / 2 && AGREE <= 9);
        assert!(source(Variant::Resolve).contains(&format!("#define AGREE {AGREE}u")));
        // Each pass's table: the root signature's four SRVs and one UAV.
        assert!(SOURCE.contains("SRV(t0, numDescriptors=4), UAV(u0, numDescriptors=1)"));
        assert_eq!(VIEWS_PER_FRAME, 3 * 5);
    }

    #[test]
    fn the_constants_are_the_root_signatures_count() {
        // `RootConstants(num32BitConstants=8, b0)` in the HLSL's root signature.
        assert_eq!(CONSTANTS, 8);
        assert!(SOURCE.contains("num32BitConstants=8"));
    }

    #[test]
    fn the_last_frame_is_compared_only_when_it_is_the_one_before() {
        assert!(history_holds(Some(41), 42, true, false));
        // Two frames apart (a frame without the pass), the same frame, none yet.
        assert!(!history_holds(Some(40), 42, true, false));
        assert!(!history_holds(Some(42), 42, true, false));
        assert!(!history_holds(None, 42, true, false));
        // A reset or a new size.
        assert!(!history_holds(Some(41), 42, true, true));
        assert!(!history_holds(Some(41), 42, false, false));
        // No overflow at the end of the count.
        assert!(!history_holds(Some(u64::MAX), 0, true, false));
    }

    #[test]
    fn the_farther_rings_try_sixteen_directions() {
        // The rings at and past WIDE, where a narrow caster falls between eight directions.
        assert_eq!(RADII.iter().filter(|&&r| r >= WIDE).count(), 3);
        assert!(RADII.iter().any(|&r| r < WIDE));
        assert!(source(Variant::Motion).contains(&format!("#define WIDE {WIDE:?}")));
    }

    #[test]
    fn each_option_adds_its_own_candidates() {
        assert_eq!(flags(false, false, true), 0);
        assert_eq!(flags(true, false, true), SHADOWS);
        assert_eq!(flags(false, true, true), REFLECTIONS);
        assert_eq!(flags(true, true, true), SHADOWS | REFLECTIONS);
        // Reflections asked for, but Ray Reconstruction gave no reflection motion this frame.
        assert_eq!(flags(false, true, false), 0);
        assert_eq!(flags(true, true, false), SHADOWS);
        // The HLSL tests the same bits.
        assert!(source(Variant::Motion).contains(&format!("#define SHADOWS_FLAG {SHADOWS}u")));
        assert!(
            source(Variant::Motion).contains(&format!("#define REFLECTIONS_FLAG {REFLECTIONS}u"))
        );
        // Two separate bits.
        assert_eq!(SHADOWS & REFLECTIONS, 0);
    }

    #[test]
    fn only_two_float_channels_are_written() {
        // Typeless formats are written through their float view.
        assert_eq!(
            writable(DXGI_FORMAT_R16G16_TYPELESS),
            Some(DXGI_FORMAT_R16G16_FLOAT)
        );
        assert_eq!(
            writable(DXGI_FORMAT_R16G16_FLOAT),
            Some(DXGI_FORMAT_R16G16_FLOAT)
        );
        assert_eq!(
            writable(DXGI_FORMAT_R32G32_FLOAT),
            Some(DXGI_FORMAT_R32G32_FLOAT)
        );
        // The shader stores a float2: four channels or integers are left alone.
        assert_eq!(writable(DXGI_FORMAT_R16G16B16A16_FLOAT), None);
        assert_eq!(writable(DXGI_FORMAT_R16G16_SINT), None);
    }
}
