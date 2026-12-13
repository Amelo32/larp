//! Hardware check for native 16-bit lowering: the card's own f32 -> f16 narrowing (DXIL
//! `fptrunc float to half` with SM 6.2 16-bit types) against the translator's exact
//! round-to-nearest-even path (`larp_shader` `Lower::f16_bits_rne`), for every f32 bit pattern.
//!
//! The shader is compiled outside the build (no binary in the repository):
//! `dxc -T cs_6_2 -enable-16bit-types -E main -Fo narrow.dxil narrow.hlsl`, the HLSL being a
//! root-signature compute program that stores `asuint16((half)asfloat(base + i))` at dword `i`
//! for `i` in `0..2^24`, `base` a root constant. Run with
//! `LARP_F16_TEST_DXIL=<narrow.dxil> cargo test -p larp-gpu --lib f16_hardware -- --ignored --nocapture`.

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

use crate::host;

/// Inputs a dispatch covers: 256 x 256 groups of 256 threads.
const CHUNK: u64 = 1 << 24;
const BYTES: u64 = CHUNK * 4;

/// The console's narrowing to nearest even, as `larp_shader`'s `rne_tests::bit_path` states it
/// (the translator's `f16_bits_rne` is checked against it for all 2^32 inputs): normal halves
/// rounded on the bits, denormal halves from the mantissa shifted into units of 2^-24, overflow
/// to infinity, a NaN keeping the top of its payload, quieted (as RDNA2 converts).
fn reference(x: u32) -> u32 {
    let sign = (x >> 16) & 0x8000;
    let a = x & 0x7FFF_FFFF;
    let rebased = a.wrapping_sub(0x3800_0000);
    let lsb = (rebased >> 13) & 1;
    let normal = rebased.wrapping_add(0xFFF).wrapping_add(lsb) >> 13;
    let normal = if normal >= 0x7C00 { 0x7C00 } else { normal };
    let normal = if a == 0x7F80_0000 { 0x7C00 } else { normal };
    let e = a >> 23;
    let s = 126u32.wrapping_sub(e).min(31);
    let mant = if e == 0 { 0 } else { (a & 0x7F_FFFF) | 0x80_0000 };
    let q = mant >> s;
    let s1 = s.wrapping_sub(1) & 31;
    let half = (mant >> s1) & 1;
    let rest = u32::from(mant & ((1u32 << s1).wrapping_sub(1)) != 0);
    let den = q.wrapping_add(half & (rest | (q & 1)));
    let r = if a < 0x3880_0000 { den } else { normal };
    let r = if a > 0x7F80_0000 { ((a >> 13) & 0x3FF) | 0x7E00 } else { r };
    r | sign
}

fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, CreationNodeMask: 1, VisibleNodeMask: 1, ..Default::default() };
    let mut resource = None;
    // SAFETY: the descriptions and the out pointer live through the call.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut resource) }.unwrap();
    resource.unwrap()
}

/// Mismatches by kind: NaN inputs, inputs below the smallest normal half, and the rest.
#[derive(Default, Debug)]
struct Mismatches {
    nan: u64,
    small: u64,
    other: u64,
    examples: Vec<(u32, u32, u32)>,
}

#[test]
#[ignore = "requires a D3D12 card and LARP_F16_TEST_DXIL"]
fn native_narrowing_matches_the_exact_path_for_every_f32() {
    let Some(path) = std::env::var_os("LARP_F16_TEST_DXIL") else {
        eprintln!("skipped: LARP_F16_TEST_DXIL is not set");
        return;
    };
    let code = std::fs::read(path).expect("the compiled narrow.dxil");
    // SAFETY: plain object creation on the default adapter; every object outlives the
    // submissions that use it (each chunk waits for its fence before the next is recorded).
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
        let device = device.unwrap();
        let root: ID3D12RootSignature = device.CreateRootSignature(0, &code).unwrap();
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&desc).unwrap();
        drop(std::mem::ManuallyDrop::into_inner(desc.pRootSignature));
        let output = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        let readback = buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let queue: ID3D12CommandQueue =
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).unwrap();
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, &pipeline).unwrap();
        list.Close().unwrap();
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let event = CreateEventW(None, false, false, None).unwrap();
        let mut found = Mismatches::default();
        for chunk in 0u64..(1 << 32) / CHUNK {
            let base = (chunk * CHUNK) as u32;
            allocator.Reset().unwrap();
            list.Reset(&allocator, &pipeline).unwrap();
            list.SetComputeRootSignature(&root);
            list.SetComputeRootUnorderedAccessView(0, output.GetGPUVirtualAddress());
            list.SetComputeRoot32BitConstant(1, base, 0);
            list.Dispatch(256, 256, 1);
            list.ResourceBarrier(&[host::transition(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyBufferRegion(&readback, 0, &output, 0, BYTES);
            list.ResourceBarrier(&[host::transition(&output, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            let value = chunk + 1;
            queue.Signal(&fence, value).unwrap();
            fence.SetEventOnCompletion(value, event).unwrap();
            assert_eq!(WaitForSingleObject(event, 30_000), WAIT_OBJECT_0, "chunk {chunk} fence wait");
            device.GetDeviceRemovedReason().unwrap();
            let mut mapped = std::ptr::null_mut();
            readback.Map(0, Some(&D3D12_RANGE { Begin: 0, End: BYTES as usize }), Some(&mut mapped)).unwrap();
            let got = std::slice::from_raw_parts(mapped.cast::<u32>(), CHUNK as usize);
            for (i, &g) in got.iter().enumerate() {
                let x = base.wrapping_add(i as u32);
                let want = reference(x);
                if g != want {
                    let a = x & 0x7FFF_FFFF;
                    if a > 0x7F80_0000 {
                        found.nan += 1;
                    } else if a < 0x3880_0000 {
                        found.small += 1;
                    } else {
                        found.other += 1;
                    }
                    if found.examples.len() < 24 && (found.examples.len() < 8 || a <= 0x7F80_0000) {
                        found.examples.push((x, g, want));
                    }
                }
            }
            readback.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
        CloseHandle(event).unwrap();
        eprintln!("mismatches: NaN inputs {}, below the smallest normal half {}, other {}", found.nan, found.small, found.other);
        for (x, g, w) in &found.examples {
            eprintln!("  {x:#010x}: card {g:#06x}, exact path {w:#06x}");
        }
        assert_eq!(found.small + found.other, 0, "native narrowing differs outside NaNs: {found:?}");
    }
}
