//! Frame-matched NGX fog guides from the title's in-place HDR fog composite.
//!
//! The composite reads and writes the scene colour in place, so Ray Reconstruction never sees
//! the scene without fog. Around each composite dispatch the colour is copied before and after,
//! and the pair is bound as `DLSSD.ColorBeforeFog` / `DLSSD.ColorAfterFog` when the same frame's
//! NGX colour is that very texture (ported from the Amelo32/larp LarpSandwich build).

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::{barriers, host::HostList, object::This, resource::HostTexture};

// CS_ApplyDiffusionInScattering and its HeatHaze variant. Both load and store
// the main scene-color UAV at table 1, descriptor 11.
pub(crate) const COMPOSITES: [&str; 2] = ["738d38d6515d3176", "2c2075d881142585"];
pub(crate) const TABLE_WORD: u32 = 5;
/// Descriptor 11 of that table, in the dwords [`crate::rrhit::checked_descriptor_handle`] takes
/// (a view descriptor is [`crate::rrhit::VIEW_DESCRIPTOR_BYTES`] = 32 bytes, 8 dwords). The
/// LarpSandwich build passed the byte offset (352) here, which reads descriptor 44.
pub(crate) const COLOR_DWORDS: u64 = 11 * 8;

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const MAX_PAIRS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Image {
    size: [u64; 2],
    format: DXGI_FORMAT,
}

struct Pair {
    image: Image,
    textures: [ID3D12Resource; 2],
}

// SAFETY: D3D12 resources are free-threaded. In-flight lists hold the Arc so
// the pool cannot acquire these textures for writing while they are in use.
unsafe impl Send for Pair {}
unsafe impl Sync for Pair {}

struct State {
    pool: Vec<Arc<Pair>>,
    latest: Option<Capture>,
}

static STATE: Mutex<State> = Mutex::new(State { pool: Vec::new(), latest: None });

pub(super) fn clear() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.latest = None;
    state.pool.clear();
}

fn pool_pair(state: &mut State, desc: D3D12_RESOURCE_DESC, image: Image) -> Option<Arc<Pair>> {
    state.pool.retain(|pair| pair.image == image || Arc::strong_count(pair) != 1);
    if let Some(pair) = state.pool.iter().find(|pair| pair.image == image && Arc::strong_count(pair) == 1) {
        return Some(pair.clone());
    }
    if state.pool.len() >= MAX_PAIRS {
        return None;
    }
    let device = &crate::host::host()?.device;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..desc };
    let make = || {
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: own descriptor and out pointer, one shader-readable color subresource.
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, REST, None, &mut texture) }.ok()?;
        let texture = texture?;
        crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &texture);
        Some(texture)
    };
    let pair = Arc::new(Pair { image, textures: [make()?, make()?] });
    state.pool.push(pair.clone());
    Some(pair)
}

#[derive(Clone, Copy)]
struct Source {
    frame: u64,
    color: usize,
    size: [u64; 2],
}

impl Source {
    fn matches(self, frame: u64, color: usize, render: [u32; 2]) -> bool {
        self.frame == frame && self.color == color
            && self.size[0] >= u64::from(render[0]) && self.size[1] >= u64::from(render[1])
    }
}

pub(crate) struct Capture {
    source: Source,
    texture: Arc<HostTexture>,
    pair: Arc<Pair>,
    layout: u32,
}

pub(crate) fn before(list: &HostList, color: This) -> Option<Capture> {
    let frame = crate::frame::current();
    let texture = crate::resource::host_copy(color)?;
    // SAFETY: the matching title resource is held by the Arc.
    let desc = unsafe { texture.texture.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1 || desc.MipLevels != 1 || desc.SampleDesc.Count != 1
        || !matches!(desc.Format, DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R11G11B10_FLOAT | DXGI_FORMAT_R32G32B32A32_FLOAT)
    {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(format = desc.Format.0, mips = desc.MipLevels, "DLSS Ray Reconstruction: the fog composite's colour view is not a plain HDR texture; no fog guides");
        }
        return None;
    }
    barriers::flush(list);
    let layout = list.layout_now(&texture)?;
    if layout == barriers::LAYOUT_UNDEFINED {
        return None;
    }
    let image = Image { size: [desc.Width, u64::from(desc.Height)], format: desc.Format };
    let pair = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.latest.as_ref().is_some_and(|capture| capture.source.frame <= frame) {
            state.latest = None;
        }
        pool_pair(&mut state, desc, image)?
    };
    let source = Source { frame, color: texture.texture.as_raw() as usize, size: image.size };
    let capture = Capture { source, texture, pair, layout };
    capture.copy(list, 0);
    list.hold(Box::new(capture.texture.clone()));
    list.hold(Box::new(capture.pair.clone()));
    Some(capture)
}

impl Capture {
    fn copy(&self, list: &HostList, index: usize) {
        let scene = &self.texture.texture;
        let snapshot = &self.pair.textures[index];
        let [to, back] = barriers::around(scene, barriers::WHOLE, self.layout, barriers::ACCESS_COPY_SOURCE);
        // SAFETY: both textures are live and have identical copy-compatible descriptions.
        // The title sees its original layout at both ends of each copy.
        unsafe {
            list.list.ResourceBarrier(&[crate::host::transition(snapshot, REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
            barriers::record_textures(&list.list, std::slice::from_ref(&to));
            list.list.CopyResource(snapshot, scene);
            barriers::record_textures(&list.list, std::slice::from_ref(&back));
            list.list.ResourceBarrier(&[crate::host::transition(snapshot, D3D12_RESOURCE_STATE_COPY_DEST, REST)]);
        }
    }

    pub(crate) fn after(self, list: &HostList) {
        self.copy(list, 1);
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.latest.as_ref().is_none_or(|capture| capture.source.frame <= self.source.frame) {
            state.latest = Some(self);
        }
    }
}

/// Use only the pair made in this frame for the very same host texture that
/// the title passed as NGX color. Across lists, the consumer inherits the
/// title's existing dependency on that fog write (and its accompanying copies).
pub(super) fn inputs(list: &HostList, color: *mut c_void, render: [u32; 2]) -> Option<[*mut c_void; 2]> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let frame = crate::frame::current();
    let capture = state.latest.as_ref()?;
    if !capture.source.matches(frame, color as usize, render) {
        // A capture of this frame that is another texture: the composite's view is not NGX's
        // colour, so the guides would be wrong. Said once, so a log shows it.
        if capture.source.frame == frame && capture.source.color != color as usize {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(?render, "DLSS Ray Reconstruction: the fog composite wrote another texture than NGX's colour; no fog guides");
            }
        }
        return None;
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(?render, "DLSS Ray Reconstruction: binding same-frame color before and after fog");
    }
    list.hold(Box::new(capture.pair.clone()));
    Some(capture.pair.textures.each_ref().map(Interface::as_raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_pair_matches_the_current_color_and_covers_the_render_rect() {
        let source = Source { frame: 30, color: 1, size: [3440, 1440] };
        assert!(source.matches(30, 1, [3440, 1440]));
        assert!(source.matches(30, 1, [2304, 960]));
        assert!(!source.matches(31, 1, [3440, 1440]));
        assert!(!source.matches(30, 2, [3440, 1440]));
        assert!(!source.matches(30, 1, [3440, 1441]));
        assert!(!source.matches(30, 1, [3441, 1440]));
    }

    /// The scene colour is descriptor 11 of the table: 11 * 32 = 352 bytes past its base.
    #[test]
    fn the_colour_view_is_descriptor_eleven_of_the_table() {
        let heap_start = 0x1_0000_0000u64;
        let heap_end = heap_start + 64 * crate::rrhit::VIEW_DESCRIPTOR_BYTES;
        let base = heap_start + 4 * crate::rrhit::VIEW_DESCRIPTOR_BYTES;
        assert_eq!(
            crate::rrhit::checked_descriptor_handle(base, COLOR_DWORDS, heap_start, heap_end),
            Some(base + 352)
        );
        // A table whose descriptor 11 would lie past the heap's end is refused.
        assert_eq!(crate::rrhit::checked_descriptor_handle(heap_end - 32 * 4, COLOR_DWORDS, heap_start, heap_end), None);
    }
}
