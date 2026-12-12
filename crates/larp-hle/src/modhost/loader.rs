//! Finding, loading, reloading SDK mods (`docs/mod-sdk/design.md`,
//! Loading). Each DLL is loaded from a copy in the temporary folder, so the
//! file in `mods\sdk\` can be rebuilt while the game runs; a newer file is
//! loaded again in its place on the next check.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use larp_mod_api::abi;
use larp_mod_api::host;

use super::{API, Loaded, ModState, Pending, as_call1, deliver, disable, guarded};

/// A loaded copy of a mod's DLL, freed when dropped.
pub(crate) struct Library {
    #[cfg(windows)]
    module: windows_sys::Win32::Foundation::HMODULE,
    source: PathBuf,
    copy: PathBuf,
    modified: Option<SystemTime>,
}

impl Drop for Library {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: the module this library loaded, freed once.
        unsafe {
            windows_sys::Win32::Foundation::FreeLibrary(self.module);
        }
        let _ = std::fs::remove_file(&self.copy);
    }
}

/// The folders SDK mods are taken from, as the plain loader's (`apps/larp`
/// `mods.rs`) with `sdk` below each.
fn folders() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent()
    {
        if let Some(root) = bin.parent() {
            dirs.push(root.join("mods").join("sdk"));
        }
        dirs.push(bin.join("mods").join("sdk"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        dirs.push(local.join("larp").join("mods").join("sdk"));
    }
    dirs
}

pub(crate) fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Every `.dll` in the folders, in name order, one per file name.
pub(crate) fn files() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in folders() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")))
            .collect();
        files.sort();
        for f in files {
            if seen.insert(stem(&f).to_ascii_lowercase()) {
                out.push(f);
            }
        }
    }
    out
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

static COPIES: AtomicU32 = AtomicU32::new(0);

#[cfg(windows)]
fn open(source: &Path) -> Result<(Library, abi::InitFn), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    let dir = std::env::temp_dir()
        .join("larp-mods")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("no folder for its copy: {e}"))?;
    let n = COPIES.fetch_add(1, Ordering::Relaxed);
    let copy = dir.join(format!("{}-{n}.dll", stem(source)));
    let modified = modified(source);
    std::fs::copy(source, &copy).map_err(|e| format!("not copied: {e}"))?;
    let wide: Vec<u16> = copy.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated path. The DLL's `DllMain` runs here.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        // SAFETY: a plain query.
        let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        let _ = std::fs::remove_file(&copy);
        return Err(format!("Windows error {code} loading it"));
    }
    let lib = Library {
        module,
        source: source.to_owned(),
        copy,
        modified,
    };
    let name = format!("{}\0", abi::ENTRY_POINT);
    // SAFETY: a loaded module and a NUL-terminated name.
    let Some(entry) = (unsafe { GetProcAddress(lib.module, name.as_ptr()) }) else {
        return Err(format!("it exports no {}", abi::ENTRY_POINT));
    };
    // SAFETY: the SDK's entry point has this signature (`larp_mod.h`).
    let init =
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, abi::InitFn>(entry) };
    Ok((lib, init))
}

#[cfg(not(windows))]
fn open(_source: &Path) -> Result<(Library, abi::InitFn), String> {
    Err("SDK mods load on Windows only".to_owned())
}

/// Calls the mod's `larp_mod_init` under the guard.
fn init(
    f: abi::InitFn,
    me: *mut abi::LarpMod,
    desc: &mut abi::ModDesc,
) -> Result<i32, (u32, usize)> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        unsafe extern "C" {
            fn larp_mod_guarded_init(
                init: abi::InitFn,
                api: *const abi::Api,
                me: *mut abi::LarpMod,
                desc: *mut abi::ModDesc,
                result: *mut i32,
                address: *mut *mut c_void,
            ) -> u32;
        }
        let (mut result, mut address) = (abi::ERR_INVALID, std::ptr::null_mut());
        // SAFETY: the entry point with the host's table, the mod's record
        // and a description sized for this ABI.
        match unsafe { larp_mod_guarded_init(f, &API, me, desc, &mut result, &mut address) } {
            0 => Ok(result),
            code => Err((code, address as usize)),
        }
    }
    #[cfg(not(windows))]
    {
        // SAFETY: as above, unguarded.
        Ok(unsafe { f(&API, me, desc) })
    }
}

/// Reads a string of the mod's description.
///
/// # Safety
/// `s` is null or NUL-terminated, alive while the mod is loaded.
unsafe fn desc_text(s: *const std::ffi::c_char) -> Option<String> {
    // SAFETY: the caller's promise.
    (!s.is_null()).then(|| {
        unsafe { std::ffi::CStr::from_ptr(s) }
            .to_string_lossy()
            .into_owned()
    })
}

/// Loads the mod at `source`.
pub(crate) fn load(source: &Path) -> Result<Loaded, String> {
    let id = stem(source);
    if !host::valid_name(&id) {
        return Err(format!(
            "its file name {id:?} is not 1-48 letters, digits, '_' or '-'"
        ));
    }
    let (lib, entry) = open(source)?;
    let state = Arc::new(ModState::new(&id));
    let mut desc = abi::ModDesc::empty();
    let result = init(entry, state.as_mod(), &mut desc).map_err(|(code, at)| {
        format!("it faulted in {} ({code:#x} at {at:#x})", abi::ENTRY_POINT)
    })?;
    if result != abi::OK {
        return Err(format!("{} returned {result}", abi::ENTRY_POINT));
    }
    // SAFETY: the mod's static strings.
    let (name, version) = unsafe { (desc_text(desc.name), desc_text(desc.version)) };
    host::check_desc(desc.abi_version, desc.size, name.as_deref())?;
    let name = name.unwrap_or_default();
    tracing::info!(mod_name = %name, version = version.as_deref().unwrap_or("?"), id, "mod host: initialised");
    Ok(Loaded {
        state,
        name,
        lib,
        desc,
        disabled: false,
    })
}

/// Unloads a mod: its `on_unload` (unless it faulted before), its storage
/// written, its DLL freed.
fn unload(mut m: Loaded) {
    if !m.disabled
        && let Some(on_unload) = m.desc.on_unload
        && let Err(fault) = guarded(as_call1(on_unload), m.desc.user, std::ptr::null_mut())
    {
        disable(&mut m, "unload", fault);
    }
    m.state.save_store(0.0, true);
}

/// Loads again each mod whose file changed since it was loaded.
pub(crate) fn reload_changed(mods: &mut [Loaded]) {
    for slot in mods.iter_mut() {
        let source = slot.lib.source.clone();
        let now = modified(&source);
        if now.is_none() || now == slot.lib.modified {
            continue;
        }
        // What the loaded copy kept, on disk before the new one reads it.
        slot.state.save_store(0.0, true);
        match load(&source) {
            Ok(new) => {
                tracing::info!(mod_name = %new.name, "mod host: reloaded");
                let old = std::mem::replace(slot, new);
                unload(old);
                deliver(slot, &Pending::new(abi::EVENT_RELOADED, 0, 0));
            }
            Err(why) => {
                // Not again until the file changes once more.
                slot.lib.modified = now;
                tracing::warn!(path = %source.display(), why, "mod host: reload failed; the loaded copy stays");
                super::notify_host(&format!("Mod {} not reloaded: {why}", stem(&source)));
            }
        }
    }
}

/// The module `address` is in, for the log.
pub(crate) fn module_of(address: usize) -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleFileNameW, GetModuleHandleExW,
        };
        let mut module = std::ptr::null_mut();
        // SAFETY: a lookup of the module holding an address; no count is taken.
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                address as *const u16,
                &mut module,
            )
        };
        if found == 0 {
            return "?".to_owned();
        }
        let mut buf = [0u16; 260];
        // SAFETY: the buffer and its length.
        let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let path = String::from_utf16_lossy(&buf[..n]);
        // The file name only: a path would carry the user's folders into logs.
        let name = path.rsplit(['\\', '/']).next().unwrap_or("?");
        format!("{name}+{:#x}", address - module as usize)
    }
    #[cfg(not(windows))]
    {
        let _ = address;
        "?".to_owned()
    }
}
