//! The setup checklist: each item's state and what fixes it.

use crate::paths::{self, Paths};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ok,
    Missing,
    /// Not checkable from here, or optional.
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    PickGameFolder,
    DownloadFiles,
    ShaderHeap,
    NvidiaApp,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub name: &'static str,
    pub state: State,
    pub detail: String,
    pub fix: Option<Fix>,
}

pub const DLSS: [&str; 3] = ["nvngx_dlss.dll", "nvngx_dlssd.dll", "nvngx_dlssg.dll"];
pub const STREAMLINE: [&str; 5] = [
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss_g.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
];
pub const AGILITY: [&str; 2] = ["D3D12Core.dll", "d3d12SDKLayers.dll"];

fn missing(dir: &std::path::Path, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter(|n| !dir.join(n).is_file())
        .map(|n| n.to_string())
        .collect()
}

/// Every check but the shader heap's (which runs a program: [`shader_heap`]).
pub fn run(p: &Paths, nvidia: bool, heap: &Option<Check>, nvidia_app_done: bool) -> Vec<Check> {
    let mut out = Vec::new();
    // The build itself.
    let build_missing: Vec<&str> = [
        ("bin\\larp.exe", p.larp_exe()),
        ("bin\\SDL3.dll", p.bin().join("SDL3.dll")),
    ]
    .into_iter()
    .filter(|(_, path)| !path.is_file())
    .map(|(n, _)| n)
    .collect();
    let shaders = std::fs::read_dir(p.bin().join("shader-replace"))
        .map(|d| d.count())
        .unwrap_or(0);
    out.push(Check {
        name: "LarpCity fork build",
        state: if build_missing.is_empty() && shaders > 0 {
            State::Ok
        } else {
            State::Missing
        },
        detail: if build_missing.is_empty() && shaders > 0 {
            format!("{} ({} replacement shaders)", p.root.display(), shaders)
        } else {
            format!(
                "missing: {} — extract the FULL zip again",
                build_missing.join(", ")
            )
        },
        fix: None,
    });
    // The game.
    let game = match p.game_dir() {
        None => Check {
            name: "Game folder",
            state: State::Missing,
            detail: "not chosen yet".into(),
            fix: Some(Fix::PickGameFolder),
        },
        Some(dir) => match paths::game_dir_problem(&dir) {
            Some(problem) => Check {
                name: "Game folder",
                state: State::Missing,
                detail: format!("{}: {problem}", dir.display()),
                fix: Some(Fix::PickGameFolder),
            },
            None => Check {
                name: "Game folder",
                state: State::Ok,
                detail: dir.display().to_string(),
                fix: Some(Fix::PickGameFolder),
            },
        },
    };
    out.push(game);
    // NVIDIA's and Microsoft's files.
    let mut absent = missing(&p.bin().join("dlss"), &DLSS);
    absent.extend(missing(&p.bin().join("streamline"), &STREAMLINE));
    absent.extend(missing(&p.bin().join("D3D12"), &AGILITY));
    out.push(Check {
        name: "NVIDIA DLSS, Streamline and DirectX 12 files",
        state: if absent.is_empty() {
            State::Ok
        } else {
            State::Missing
        },
        detail: if absent.is_empty() {
            "all 10 files in bin\\ (downloaded from NVIDIA and Microsoft, signatures checked)"
                .into()
        } else {
            format!(
                "missing {}: {} (about 410 MB from the official sources)",
                absent.len(),
                absent.join(", ")
            )
        },
        fix: Some(Fix::DownloadFiles),
    });
    if nvidia {
        out.push(heap.clone().unwrap_or(Check {
            name: "NVIDIA shader heap (2048 MiB)",
            state: State::Info,
            detail: "checking…".into(),
            fix: Some(Fix::ShaderHeap),
        }));
        out.push(Check {
            name: "NVIDIA App: frame generation preset B and V-Sync On for LarpSandwich's engines",
            state: if nvidia_app_done { State::Ok } else { State::Info },
            detail: if nvidia_app_done {
                "marked as done".into()
            } else {
                "NVIDIA App > Graphics > Program settings > Add LarpSandwich\\bin\\larp.exe and LarpSandwich\\bin\\larp-znver5.exe: DLSS Override - Model Presets > Custom > Frame Generation preset B, and Vertical Sync On, for each".into()
            },
            fix: Some(Fix::NvidiaApp),
        });
    }
    out
}

/// The engine the shader heap is read and set with, and the extra program names its NVIDIA
/// profile must also cover: LarpSandwich's own `larp.exe` with its Zen 5 engine, the one the game
/// runs from, else this folder's `larp.exe` (before LarpSandwich is installed).
pub fn heap_engine(p: &Paths) -> (std::path::PathBuf, &'static [&'static str]) {
    let sandwich = crate::update::sandwich_dir(&p.root).join("bin").join("larp.exe");
    if sandwich.is_file() { (sandwich, &["larp-znver5.exe"]) } else { (p.larp_exe(), &[]) }
}

/// `nv-profile`'s arguments for `extra` names (and the heap size to set, if any).
pub fn heap_args(extra: &[&str], mb: Option<u32>) -> Vec<String> {
    let mut args = vec!["nv-profile".to_owned()];
    if let Some(mb) = mb {
        args.extend(["--mb".to_owned(), mb.to_string()]);
    }
    for e in extra {
        args.extend(["--exe".to_owned(), (*e).to_owned()]);
    }
    args
}

/// From `nv-profile`'s status (a line per program, `<name>: … shader heap <MiB> MiB …`): the
/// smallest heap any listed program has, `None` when one has none or no program is listed.
fn least_heap(text: &str) -> Option<u32> {
    let mut least: Option<u32> = None;
    for line in text.lines().filter(|l| l.contains(".exe:")) {
        let mib = line
            .split("shader heap ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse::<u32>().ok())?;
        least = Some(least.map_or(mib, |l| l.min(mib)));
    }
    least
}

/// The NVIDIA driver's shader heap for the game's engines ([`heap_engine`], `larp.exe nv-profile`).
pub fn shader_heap(p: &Paths) -> Check {
    let name = "NVIDIA shader heap (2048 MiB)";
    let (exe, extra) = heap_engine(p);
    let args = heap_args(extra, None);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let names = std::iter::once("larp.exe").chain(extra.iter().copied()).collect::<Vec<_>>().join(" and ");
    match crate::util::run_hidden(&exe, &args) {
        Ok((_, text)) => match least_heap(&text) {
            Some(m) if m >= 1024 => Check {
                name,
                state: State::Ok,
                detail: format!("{m} MiB for {names}"),
                fix: Some(Fix::ShaderHeap),
            },
            _ => Check {
                name,
                state: State::Missing,
                detail: format!("not set for {names}: prevents Device Lost crashes (needs Administrator once)"),
                fix: Some(Fix::ShaderHeap),
            },
        },
        Err(e) => Check {
            name,
            state: State::Info,
            detail: format!("could not run {}: {e}", exe.display()),
            fix: Some(Fix::ShaderHeap),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_heap_counts_only_when_every_engine_has_one() {
        let both = "larp.exe: profile \"Larp (shader heap)\", shader heap 2048 MiB (0x80000000)\nlarp-znver5.exe: profile \"Larp (shader heap)\", shader heap 1024 MiB (0x40000000)\n";
        assert_eq!(super::least_heap(both), Some(1024));
        assert_eq!(super::least_heap("larp.exe: profile \"Larp (shader heap)\", shader heap 2048 MiB\nlarp-znver5.exe: no profile\n"), None);
        assert_eq!(super::least_heap(""), None);
        assert_eq!(super::heap_args(&["larp-znver5.exe"], Some(2048)), ["nv-profile", "--mb", "2048", "--exe", "larp-znver5.exe"]);
        assert_eq!(super::heap_args(&[], None), ["nv-profile"]);
    }
}
