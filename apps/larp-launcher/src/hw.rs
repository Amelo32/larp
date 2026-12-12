//! This PC: the graphics card (DXGI), its memory, the processor, the system memory and
//! the main display's size.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Clone, Debug)]
pub struct Hardware {
    pub gpu: String,
    pub vendor: Vendor,
    pub vram_mb: u64,
    pub ram_gb: u64,
    pub threads: u32,
    pub cpu: String,
    /// The main display's mode in pixels.
    pub display: (u32, u32),
}

impl Hardware {
    pub fn summary(&self) -> String {
        format!(
            "{} ({:.0} GB) · {} · {} threads · {} GB RAM · display {}x{}",
            if self.gpu.is_empty() {
                "graphics card not found"
            } else {
                &self.gpu
            },
            self.vram_mb as f64 / 1024.0,
            if self.cpu.is_empty() {
                "processor"
            } else {
                &self.cpu
            },
            self.threads,
            self.ram_gb,
            self.display.0,
            self.display.1
        )
    }
}

pub fn detect() -> Hardware {
    let (gpu, vendor, vram_mb) = gpu();
    Hardware {
        gpu,
        vendor,
        vram_mb,
        ram_gb: ram_gb(),
        threads: std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(0),
        cpu: cpu_name(),
        display: display(),
    }
}

/// The adapter with the most dedicated memory (the discrete card on a laptop).
fn gpu() -> (String, Vendor, u64) {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    let mut best = (String::new(), Vendor::Other, 0u64);
    // SAFETY: COM factory and adapters are released when dropped.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return best;
        };
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let mb = desc.DedicatedVideoMemory as u64 >> 20;
            if mb > best.2 {
                let len = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                let vendor = match desc.VendorId {
                    0x10de => Vendor::Nvidia,
                    0x1002 => Vendor::Amd,
                    0x8086 => Vendor::Intel,
                    _ => Vendor::Other,
                };
                best = (
                    String::from_utf16_lossy(&desc.Description[..len])
                        .trim()
                        .to_owned(),
                    vendor,
                    mb,
                );
            }
        }
    }
    best
}

fn ram_gb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure's size is set.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
        (m.ullTotalPhys + (1 << 29)) >> 30
    } else {
        0
    }
}

fn cpu_name() -> String {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let key = HSTRING::from(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let value = HSTRING::from("ProcessorNameString");
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes are passed together.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_owned()
}

/// The main display's current mode, in real pixels whatever the scaling.
pub fn display() -> (u32, u32) {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: the structure's size is set; no device name names the main display.
    if unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool() {
        (mode.dmPelsWidth, mode.dmPelsHeight)
    } else {
        (2560, 1440)
    }
}
