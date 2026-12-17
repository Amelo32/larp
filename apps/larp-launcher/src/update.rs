//! Signed updates from the fork's GitHub releases, off unless the player turns them on.
//!
//! A release carries the UPDATE zip, `SHA256SUMS.txt` and `SHA256SUMS.txt.sig`: the release
//! workflow signs the sums with the fork's Ed25519 key (a GitHub Actions secret) and this
//! launcher holds the public key ([`PUBLIC_KEY`]). An update is installed only when the
//! signature checks and the zip's SHA-256 is the one the signed sums name: a changed file,
//! a changed sums file or a release made without the key is refused. Only files under the
//! zip's `Larp/` folder are written, never the data, cache, logs or `game-dir.txt`, and the
//! files replaced are kept in `backups\<version>\` first.

use std::io::Read;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

pub const REPO: &str = "Amelo32/larp";
/// The fork's update signing key (Ed25519, public half).
pub const PUBLIC_KEY: &str = "d4cbf04c6725ce790cbaa67ccb6ca13cbca01d8e7ace0bf10472bab356b56510";

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub zip_name: String,
    pub zip_url: String,
    pub sums_url: String,
    pub sig_url: Option<String>,
    /// The release's larp-more-better build (`larp-more-better-<tag>.zip`): name and address.
    /// Its SHA-256 is in the same signed checksums as the UPDATE zip.
    pub more_better: Option<(String, String)>,
    pub notes: String,
    /// Whether this release changes the updater's security code, against the installed release
    /// ([`review`]); set by the check, `None` until then.
    pub review: Option<Review>,
}

/// The files that make the updater safe: the signature and checksum checks, the fork's key and
/// the install ([`install`], [`extract`]), the scan of a download, the signing tool, the release
/// and baseline workflows that sign, the packaging, and the launcher's dependencies (the crypto
/// crates). A release that changes any of them is flagged before it can be installed.
pub const SECURITY_FILES: &[&str] = &[
    "apps/larp-launcher/src/update.rs",
    "apps/larp-launcher/src/scan.rs",
    "apps/larp-launcher/src/bin/larp-sign.rs",
    "apps/larp-launcher/Cargo.toml",
    ".github/workflows/release-fork.yml",
    ".github/workflows/sign-baseline.yml",
    "tools/package-fork.ps1",
];

/// One security file a release changes: lines added and removed, or the file gone or new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touched {
    pub path: &'static str,
    pub added: usize,
    pub removed: usize,
    pub gone: bool,
    pub new: bool,
}

/// What a release does to the updater's security code, against the installed release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Review {
    /// None of [`SECURITY_FILES`] differs.
    Clean,
    /// These differ: the player checks them on GitHub before installing.
    Flagged {
        from: String,
        to: String,
        files: Vec<Touched>,
    },
    /// The comparison could not be made (no release installed, GitHub unreachable): treated as
    /// flagged, since nothing shows the security code is unchanged.
    Unchecked(String),
}

impl Review {
    /// Whether the player must check the changes before installing.
    pub fn needs_review(&self) -> bool {
        !matches!(self, Review::Clean)
    }
}

/// The tag of the installed version (`1.5.2` -> `fork-v1.5.2`), or `None` for a build that is
/// not a release (a dated local build, an unknown version).
pub fn installed_tag(have: &str) -> Option<String> {
    let v = have.trim().trim_start_matches("fork-").trim_start_matches('v');
    let (numbers, _, _) = version_key(v)?;
    (numbers.len() == 3 && numbers[0] < 1000).then(|| format!("fork-v{v}"))
}

/// Lines added and removed between two versions of a file, as a multiset of lines (line ends
/// and trailing spaces left out): enough to show that something was taken away.
pub fn touched(path: &'static str, old: &[u8], new: &[u8]) -> Touched {
    use std::collections::HashMap;
    let lines = |b: &[u8]| -> HashMap<String, usize> {
        let mut m = HashMap::new();
        for l in String::from_utf8_lossy(b).lines() {
            *m.entry(l.trim_end().to_owned()).or_insert(0) += 1;
        }
        m
    };
    let (a, b) = (lines(old), lines(new));
    let count = |x: &HashMap<String, usize>, y: &HashMap<String, usize>| -> usize {
        x.iter().map(|(l, n)| n.saturating_sub(*y.get(l).unwrap_or(&0))).sum()
    };
    Touched { path, added: count(&b, &a), removed: count(&a, &b), gone: false, new: false }
}

/// A file of the fork's repository at `tag`: `Ok(None)` when the tag has no such file.
fn file_at(tag: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
    let url = format!("https://raw.githubusercontent.com/{REPO}/{tag}/{path}");
    match agent().get(&url).header("User-Agent", "LarpLauncher").call() {
        Ok(mut resp) => {
            let mut out = Vec::new();
            resp.body_mut()
                .as_reader()
                .take(8 << 20)
                .read_to_end(&mut out)
                .map_err(|e| format!("{url}: {e}"))?;
            Ok(Some(out))
        }
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(format!("{url}: {e}")),
    }
}

/// Compares [`SECURITY_FILES`] at the installed release and at `tag`, from the repository's
/// tagged sources on GitHub (not from the release itself, which its own workflow made).
pub fn review(have: &str, tag: &str) -> Review {
    let Some(from) = installed_tag(have) else {
        return Review::Unchecked(format!(
            "the installed version ({}) is not a release of the fork, so there is nothing to compare with",
            if have.is_empty() { "unknown" } else { have }
        ));
    };
    let mut files = Vec::new();
    for &path in SECURITY_FILES {
        let (old, new) = match (file_at(&from, path), file_at(tag, path)) {
            (Ok(o), Ok(n)) => (o, n),
            (Err(e), _) | (_, Err(e)) => return Review::Unchecked(e),
        };
        match (old, new) {
            (Some(o), Some(n)) => {
                let t = touched(path, &o, &n);
                if t.added + t.removed > 0 {
                    files.push(t);
                }
            }
            (Some(o), None) => files.push(Touched { gone: true, ..touched(path, &o, b"") }),
            (None, Some(n)) => files.push(Touched { new: true, ..touched(path, b"", &n) }),
            (None, None) => {}
        }
    }
    if files.is_empty() {
        Review::Clean
    } else {
        Review::Flagged { from, to: tag.to_owned(), files }
    }
}

/// The installed version: `VERSION.txt` beside the launcher (the package writes it).
pub fn installed(root: &Path) -> String {
    std::fs::read_to_string(root.join("VERSION.txt"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .https_only(true)
        .build()
        .into()
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut resp = agent()
        .get(url)
        .header("User-Agent", "LarpLauncher")
        .header(
            "Accept",
            "application/vnd.github+json, application/octet-stream",
        )
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let mut out = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(limit)
        .read_to_end(&mut out)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(out)
}

/// Which releases the launcher offers: stable ones, or pre-releases too. Both are built, signed
/// and checked the same way ([`install`]); a pre-release is the next version before it is
/// called stable (larpcity's newest work merged in, for testing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    PreRelease,
}

/// The latest release of the fork on `channel`: GitHub's latest (which is never a pre-release)
/// for stable, the newest version of all its releases for pre-release.
pub fn latest(channel: Channel) -> Result<Release, String> {
    let api = format!("https://api.github.com/repos/{REPO}/releases");
    let v: serde_json::Value = match channel {
        Channel::Stable => {
            serde_json::from_slice(&get(&format!("{api}/latest"), 4 << 20)?).map_err(|e| e.to_string())?
        }
        Channel::PreRelease => {
            let all: serde_json::Value =
                serde_json::from_slice(&get(&format!("{api}?per_page=30"), 8 << 20)?).map_err(|e| e.to_string())?;
            all.as_array()
                .ok_or("no release list")?
                .iter()
                .filter(|r| !r["draft"].as_bool().unwrap_or(false))
                .filter_map(|r| Some((version_key(r["tag_name"].as_str()?)?, r)))
                .max_by(|a, b| a.0.cmp(&b.0))
                .map(|(_, r)| r.clone())
                .ok_or("no release")?
        }
    };
    release_of(&v)
}

/// Every release of the fork the player can pick ([`install`] checks it like any update): not a
/// draft, with an UPDATE zip and checksums, newest version first.
pub fn releases() -> Result<Vec<Release>, String> {
    let api = format!("https://api.github.com/repos/{REPO}/releases?per_page=50");
    let all: serde_json::Value = serde_json::from_slice(&get(&api, 16 << 20)?).map_err(|e| e.to_string())?;
    let found = all
        .as_array()
        .ok_or("no release list")?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| Some((r["tag_name"].as_str()?.to_owned(), r)));
    let mut found: Vec<(String, Release)> =
        found.filter_map(|(tag, r)| Some((tag, release_of(r).ok()?))).collect();
    let order = newest_first(found.iter().map(|(tag, _)| tag.as_str()));
    let mut by_tag: std::collections::HashMap<String, Release> = found.drain(..).collect();
    Ok(order.into_iter().filter_map(|tag| by_tag.remove(&tag)).collect())
}

/// `tags` newest version first ([`version_key`]); tags with no version left out.
fn newest_first<'a>(tags: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut keyed: Vec<_> = tags.filter_map(|t| Some((version_key(t)?, t.to_owned()))).collect();
    keyed.sort_by(|a, b| b.0.cmp(&a.0));
    keyed.into_iter().map(|(_, t)| t).collect()
}

/// The release a GitHub release object describes: its tag, UPDATE zip, checksums and signature.
fn release_of(v: &serde_json::Value) -> Result<Release, String> {
    let tag = v["tag_name"]
        .as_str()
        .ok_or("no tag in the release")?
        .to_owned();
    let assets = v["assets"].as_array().ok_or("no assets")?;
    let find = |pred: &dyn Fn(&str) -> bool| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            if pred(name) {
                Some((
                    name.to_owned(),
                    a["browser_download_url"].as_str()?.to_owned(),
                ))
            } else {
                None
            }
        })
    };
    let (zip_name, zip_url) =
        find(&|n| n.ends_with("-UPDATE.zip")).ok_or("the release has no UPDATE zip")?;
    let (_, sums_url) =
        find(&|n| n == "SHA256SUMS.txt").ok_or("the release has no SHA256SUMS.txt")?;
    let sig_url = find(&|n| n == "SHA256SUMS.txt.sig").map(|(_, u)| u);
    let more_better = find(&|n| n.starts_with(MORE_BETTER_PREFIX) && n.ends_with(".zip"));
    let notes = v["body"]
        .as_str()
        .unwrap_or("")
        .lines()
        .take(6)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Release {
        tag,
        zip_name,
        zip_url,
        sums_url,
        sig_url,
        more_better,
        notes,
        review: None,
    })
}

/// The latest tuning baseline from the fork's repository, only with a valid signature by the
/// fork's key (`docs/tuning/baseline.ini.sig`).
pub fn fetch_baseline() -> Result<String, String> {
    let base =
        format!("https://raw.githubusercontent.com/{REPO}/local-131/docs/tuning/baseline.ini");
    let text = get(&base, 1 << 20)?;
    let sig = get(&format!("{base}.sig"), 4096).map_err(|_| {
        "the baseline on GitHub has no signature (baseline.ini.sig): not used. It is signed by the fork's workflow; a missing signature means that signing was turned off or removed".to_owned()
    })?;
    verify_signature(&text, &String::from_utf8_lossy(&sig))
        .map_err(|_| "the baseline's signature does not match: not used".to_owned())?;
    String::from_utf8(text).map_err(|_| "the baseline is not text".to_owned())
}

/// A version's order: its numbers, then a stable release after the pre-releases of the same
/// numbers, then the pre-release's own number (`1.5.1` < `1.6.0-pre.1` < `1.6.0-pre.2` < `1.6.0`).
/// `fork-` and `v` in front are left out; `None` for a version with no numbers.
fn version_key(v: &str) -> Option<(Vec<u32>, bool, u32)> {
    let v = v.trim().trim_start_matches("fork-").trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    };
    let numbers: Vec<u32> = core.split('.').map_while(|p| p.parse().ok()).collect();
    if numbers.is_empty() {
        return None;
    }
    let pre_number = pre.map_or(0, |p| {
        let digits: String = p.chars().rev().take_while(char::is_ascii_digit).collect();
        digits.chars().rev().collect::<String>().parse().unwrap_or(0)
    });
    Some((numbers, pre.is_none(), pre_number))
}

/// Whether `v` (1.6.0-pre.1, fork-v1.6.0-pre.1) is a pre-release: a version with a suffix.
pub fn is_pre_release(v: &str) -> bool {
    version_key(v).is_some_and(|(_, stable, _)| !stable)
}

/// Whether `tag` (fork-v1.3.0, fork-v1.6.0-pre.1) is newer than `have` (v1.2.0 / fork-v1.2.0 /
/// 1.6.0-pre.1 / empty or unreadable: anything is newer).
pub fn newer(tag: &str, have: &str) -> bool {
    match (version_key(tag), version_key(have)) {
        (Some(a), Some(b)) => a > b,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

/// Checks `sums` against its signature with the fork's key.
pub fn verify_signature(sums: &[u8], sig_hex: &str) -> Result<(), String> {
    let key = crate::util::hex_bytes::<32>(PUBLIC_KEY).ok_or("bad built-in key")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|e| e.to_string())?;
    let sig =
        crate::util::hex_bytes::<64>(sig_hex).ok_or("the signature file is not a signature")?;
    key.verify_strict(sums, &Signature::from_bytes(&sig))
        .map_err(|_| "the signature does not match: update refused".to_owned())
}

/// The SHA-256 the signed sums give for `name`.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, file) = (parts.next()?, parts.next()?);
        (file == name).then(|| hash.to_ascii_lowercase())
    })
}

/// Downloads, verifies and installs `rel` into `root`. `progress` gets status lines.
pub fn install(
    root: &Path,
    rel: &Release,
    scan: bool,
    progress: &dyn Fn(String),
) -> Result<String, String> {
    let zip = verified_download(rel, &rel.zip_name, &rel.zip_url, progress)?;
    if scan {
        crate::scan::check(root, &zip, progress)?;
    }
    progress("Installing…".into());
    extract(root, zip, &rel.tag)
}

/// The file name every larp-more-better build of a release starts with.
pub const MORE_BETTER_PREFIX: &str = "larp-more-better-";

/// Files of a larp-more-better install that hold the player's own settings: written only where
/// the install has none yet.
const MORE_BETTER_KEPT: &[&str] = &["options.ini", "bindings.ini", "env.ini"];

/// Where the larp-more-better build is installed: `LarpMoreBetter` beside the LarpCity folder,
/// since its files and launcher are its own.
pub fn more_better_dir(root: &Path) -> PathBuf {
    root.parent().unwrap_or(root).join("LarpMoreBetter")
}

/// Downloads, verifies and installs `rel`'s larp-more-better build into [`more_better_dir`]:
/// checked against the same signed checksums as the UPDATE zip and scanned the same way. The
/// game folder LarpCity uses (`game-dir.txt`) is given to a new install.
pub fn install_more_better(
    root: &Path,
    rel: &Release,
    scan: bool,
    progress: &dyn Fn(String),
) -> Result<String, String> {
    let (name, url) = rel.more_better.as_ref().ok_or("this release has no larp-more-better build")?;
    let zip = verified_download(rel, name, url, progress)?;
    let dest = more_better_dir(root);
    // The scan flags what is new against the installed copy. A first install has none, so every
    // script and DLL of larp-more-better's own launcher is new: there the findings are counted, not
    // a reason to stop (the signature above is what says the zip is the fork's). An update of an
    // install is scanned as any update is.
    if scan && dest.join("bin").join("larp.exe").is_file() {
        crate::scan::check(&dest, &zip, progress)?;
    } else if scan {
        let found = crate::scan::scan_zip(&dest, &zip)?;
        progress(format!(
            "Security scan: first install of larp-more-better, so all {} findings are its own files (its PowerShell launcher downloads, writes the registry and calls Windows); not a reason to stop. Later updates of it are checked against this install.",
            found.len()
        ));
    }
    progress(format!("Installing larp-more-better into {}…", dest.display()));
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let game_dir = dest.join("game-dir.txt");
    if !game_dir.exists()
        && let Ok(have) = std::fs::read(root.join("game-dir.txt"))
    {
        std::fs::write(&game_dir, have).map_err(|e| format!("{}: {e}", game_dir.display()))?;
    }
    let done = extract_into(&dest, zip, &rel.tag, MORE_BETTER_KEPT)?;
    let nvidia = fill_nvidia(root, &dest, progress)?;
    Ok(format!("larp-more-better: {done} {nvidia} Start it with larp-launcher.exe in {}.", dest.display()))
}

/// NVIDIA DLSS 310.9.16 and Streamline 2.14.16: the DLLs larp-more-better v0.6.3 ships, by their
/// SHA-256. The fork's zip leaves them out (their licence), so [`fill_nvidia`] puts the same files
/// in: larp-more-better runs with exactly the versions it was made with.
const NVIDIA_DLSS: &str = "310.9.16";
const NVIDIA_STREAMLINE: &str = "2.14.16";
enum NvidiaSource {
    /// `lib/Windows_x86_64/rel/<name>` of github.com/NVIDIA/DLSS at [`NVIDIA_DLSS`].
    Dlss(&'static str),
    /// `bin/x64/<name>` of the Streamline SDK zip at [`NVIDIA_STREAMLINE`].
    Streamline(&'static str),
}
const NVIDIA_FILES: &[(&str, &str, NvidiaSource)] = &[
    ("bin/dlss/nvngx_dlss.dll", "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e", NvidiaSource::Dlss("nvngx_dlss.dll")),
    ("bin/dlss/nvngx_dlssd.dll", "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee", NvidiaSource::Dlss("nvngx_dlssd.dll")),
    ("bin/dlss/nvngx_dlssg.dll", "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7", NvidiaSource::Dlss("nvngx_dlssg.dll")),
    ("bin/streamline/nvngx_dlss.dll", "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e", NvidiaSource::Dlss("nvngx_dlss.dll")),
    ("bin/streamline/nvngx_dlssg.dll", "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7", NvidiaSource::Dlss("nvngx_dlssg.dll")),
    ("bin/streamline/sl.common.dll", "38eea3b4209afc455636ea372b5933d65fcc13becec6c84d101dcfc4d8648f75", NvidiaSource::Streamline("sl.common.dll")),
    ("bin/streamline/sl.dlss.dll", "18871eea87c90345da97d8109faa81ea7d5840e8d99b51b55b0e46cfa177f84e", NvidiaSource::Streamline("sl.dlss.dll")),
    ("bin/streamline/sl.dlss_g.dll", "3ed9538df724993bea8a050195a6a78b9c8c8a566d5b05ade477aab3c390e90f", NvidiaSource::Streamline("sl.dlss_g.dll")),
    ("bin/streamline/sl.interposer.dll", "b1d7395aebd7b9722841d64dcf7433680020b6a8e421f851c16d5ba0c2182edf", NvidiaSource::Streamline("sl.interposer.dll")),
    ("bin/streamline/sl.pcl.dll", "5698c38e722318681f215c9fe68e45b9bedd51378acc699d8eee26e961e57770", NvidiaSource::Streamline("sl.pcl.dll")),
    ("bin/streamline/sl.reflex.dll", "443577e869352436ff7ec8f4d9c90418d3e95368436ce219261e0f4f07a38122", NvidiaSource::Streamline("sl.reflex.dll")),
];

/// Puts larp-more-better's NVIDIA DLLs ([`NVIDIA_FILES`]) into `dest`: a file already there with
/// its SHA-256 stays; else the same bytes from the LarpCity install at `root` (its Setup
/// downloads the same versions); else downloaded from NVIDIA's GitHub. Every file is written only
/// when its SHA-256 is the listed one.
fn fill_nvidia(root: &Path, dest: &Path, progress: &dyn Fn(String)) -> Result<String, String> {
    let digest = |b: &[u8]| crate::util::hex(&Sha256::digest(b));
    let local = |p: &Path, want: &str| std::fs::read(p).ok().filter(|b| digest(b) == want);
    let mut streamline: Option<zip::ZipArchive<std::io::Cursor<Vec<u8>>>> = None;
    let (mut kept, mut copied, mut downloaded) = (0, 0, 0);
    for (path, want, source) in NVIDIA_FILES {
        let target = dest.join(path);
        if local(&target, want).is_some() {
            kept += 1;
            continue;
        }
        let name = match source {
            NvidiaSource::Dlss(n) | NvidiaSource::Streamline(n) => *n,
        };
        // The LarpCity install keeps the DLSS DLLs in bin\dlss only.
        let from_larpcity = local(&root.join(path), want).or_else(|| match source {
            NvidiaSource::Dlss(_) => local(&root.join("bin/dlss").join(name), want),
            NvidiaSource::Streamline(_) => None,
        });
        let bytes = if let Some(b) = from_larpcity {
            copied += 1;
            b
        } else {
            let b = match source {
                NvidiaSource::Dlss(n) => {
                    progress(format!("Downloading NVIDIA DLSS {NVIDIA_DLSS} {n} from NVIDIA's GitHub…"));
                    get(&format!("https://raw.githubusercontent.com/NVIDIA/DLSS/v{NVIDIA_DLSS}/lib/Windows_x86_64/rel/{n}"), 128 << 20)?
                }
                NvidiaSource::Streamline(n) => {
                    if streamline.is_none() {
                        progress(format!("Downloading NVIDIA Streamline {NVIDIA_STREAMLINE} from NVIDIA's GitHub (about 265 MB)…"));
                        let z = get(&format!("https://github.com/NVIDIA-RTX/Streamline/releases/download/v{NVIDIA_STREAMLINE}/streamline-sdk-v{NVIDIA_STREAMLINE}.zip"), 512 << 20)?;
                        streamline = Some(zip::ZipArchive::new(std::io::Cursor::new(z)).map_err(|e| e.to_string())?);
                    }
                    let archive = streamline.as_mut().expect("just opened");
                    let wanted = format!("bin/x64/{n}");
                    let index = (0..archive.len())
                        .find(|&i| archive.by_index(i).is_ok_and(|e| e.name().is_ok_and(|n| n.replace('\\', "/").ends_with(&wanted))))
                        .ok_or_else(|| format!("the Streamline SDK has no {wanted}"))?;
                    let mut data = Vec::new();
                    archive.by_index(index).map_err(|e| e.to_string())?.read_to_end(&mut data).map_err(|e| e.to_string())?;
                    data
                }
            };
            downloaded += 1;
            b
        };
        let got = digest(&bytes);
        if got != *want {
            return Err(format!("NVIDIA {path}: SHA-256 {got} is not larp-more-better's {want}: not written"));
        }
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(format!(
        "NVIDIA DLSS {NVIDIA_DLSS} and Streamline {NVIDIA_STREAMLINE} as larp-more-better ships them: {kept} already there, {copied} from your LarpCity install, {downloaded} downloaded from NVIDIA."
    ))
}

/// `name` of `rel` (at `url`), downloaded only when the release's checksums carry a valid
/// signature by the fork's key and returned only when its SHA-256 is the one they name.
fn verified_download(rel: &Release, name: &str, url: &str, progress: &dyn Fn(String)) -> Result<Vec<u8>, String> {
    if crate::util::process_running("larp.exe") {
        return Err("close the game first".into());
    }
    let sig_url = rel
        .sig_url
        .as_ref()
        .ok_or("this release is not signed (the fork's workflow signs every release since v1.4.2): update refused")?;
    progress("Downloading the signed checksums…".into());
    let sums = get(&rel.sums_url, 1 << 20)?;
    let sig = get(sig_url, 4096)?;
    verify_signature(&sums, &String::from_utf8_lossy(&sig))?;
    let sums_text = String::from_utf8_lossy(&sums).into_owned();
    let want = sum_for(&sums_text, name).ok_or_else(|| format!("the signed checksums do not name {name}"))?;
    progress(format!("Signature OK. Downloading {name}…"));
    let zip = get(url, 512 << 20)?;
    let got = crate::util::hex(&Sha256::digest(&zip));
    if got != want {
        return Err(format!(
            "the download's SHA-256 {got} is not the signed {want}: update refused"
        ));
    }
    progress("Checksum OK.".into());
    Ok(zip)
}

/// The release tag a zip's name gives (`larp-fork-v1.3.0-windows-nvidia-UPDATE.zip` → `fork-v1.3.0`).
pub fn tag_of_zip(name: &str) -> Option<String> {
    let rest = name.strip_prefix("larp-fork-")?;
    let version = rest.split("-windows").next()?;
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    let numbered = |v: &str| v.split('.').all(digits);
    // v1.2.3, or a pre-release v1.2.3-pre.4
    let v = version.strip_prefix('v')?;
    let ok = match v.split_once('-') {
        None => numbered(v),
        Some((core, pre)) => numbered(core) && pre.strip_prefix("pre.").is_some_and(digits),
    };
    ok.then(|| format!("fork-{version}"))
}

/// How a zip the player chose was checked.
pub enum ZipCheck {
    /// Its SHA-256 is the one the release's signed checksums give.
    Signed,
    /// Its SHA-256 is the one the release's (unsigned) checksums give.
    Listed,
}

/// Installs an UPDATE zip the player downloaded and chose: only when its SHA-256 is the one the
/// fork's GitHub release of that version publishes in `SHA256SUMS.txt` (and that file's
/// signature, where the release has one, checks). The preferred way: the player gets the file
/// from the release page themselves and the launcher checks it before writing anything.
pub fn install_zip(
    root: &Path,
    path: &Path,
    scan: bool,
    progress: &dyn Fn(String),
) -> Result<String, String> {
    if crate::util::process_running("larp.exe") {
        return Err("close the game first".into());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tag = tag_of_zip(&name).ok_or(
        "not a fork UPDATE or FULL zip by its name (larp-fork-v…-windows-nvidia-UPDATE.zip)",
    )?;
    let zip = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let got = crate::util::hex(&Sha256::digest(&zip));
    progress(format!(
        "Checking {name} against the checksums of release {tag}…"
    ));
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let sums = get(&format!("{base}/SHA256SUMS.txt"), 1 << 20).map_err(|e| {
        format!("the release's checksums could not be read ({e}): nothing installed")
    })?;
    let check = match get(&format!("{base}/SHA256SUMS.txt.sig"), 4096) {
        Ok(sig) => {
            verify_signature(&sums, &String::from_utf8_lossy(&sig))?;
            ZipCheck::Signed
        }
        Err(_) => ZipCheck::Listed,
    };
    let want = sum_for(&String::from_utf8_lossy(&sums), &name)
        .ok_or("the release's checksums do not name this file: nothing installed")?;
    if got != want {
        return Err(format!(
            "this file's SHA-256 {got} is not the release's {want}: nothing installed (download it again from the release page)"
        ));
    }
    progress(match check {
        ZipCheck::Signed => "Checksum matches the release's signed checksums. Installing…".to_owned(),
        ZipCheck::Listed if newer(&tag, "fork-v1.4.1") => format!("WARNING: release {tag} is not signed, though the fork's workflow signs every release since v1.4.2 (signing was turned off or removed, or the release was not made by that workflow). The checksum matches its published list. Installing because you chose this file…"),
        ZipCheck::Listed => "Checksum matches the release's published checksums (that release is not signed). Installing…".to_owned(),
    });
    if scan {
        crate::scan::check(root, &zip, progress)?;
    }
    extract(root, zip, &tag)
}

/// Writes the files under the zip's `Larp/` into `root`, keeping the replaced ones.
fn extract(root: &Path, zip: Vec<u8>, tag: &str) -> Result<String, String> {
    extract_into(root, zip, tag, &[])
}

/// [`extract`], leaving each of `kept` (a path under `Larp/`) alone where `root` has it already.
fn extract_into(root: &Path, zip: Vec<u8>, tag: &str, kept: &[&str]) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| e.to_string())?;
    let backup = root
        .join("backups")
        .join(format!("before-{}-{}", tag, crate::util::stamp()));
    let own_exe = std::env::current_exe().ok();
    let (mut written, mut same) = (0, 0);
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        // Only what lies under `Larp/`, by a name that stays inside it.
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Ok(rel_path) = name.strip_prefix("Larp") else {
            continue;
        };
        let first = rel_path
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase());
        if matches!(
            first.as_deref(),
            Some("data" | "cache" | "logs" | "backups" | "game-dir.txt") | None
        ) {
            continue;
        }
        let dest = root.join(rel_path);
        if dest.is_file() && kept.iter().any(|k| rel_path == Path::new(k)) {
            same += 1;
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        // Only what changed is written: a file already as the release has it is left alone
        // (no backup, no new write time).
        if std::fs::read(&dest).is_ok_and(|have| have == data) {
            same += 1;
            continue;
        }
        if dest.is_file() {
            let keep = backup.join(rel_path);
            if let Some(dir) = keep.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            // The running launcher cannot be overwritten, but it can be moved aside.
            if own_exe.as_deref().is_some_and(|own| same_file(own, &dest)) {
                std::fs::rename(&dest, &keep).map_err(|e| format!("{}: {e}", dest.display()))?;
            } else {
                std::fs::copy(&dest, &keep).map_err(|e| format!("{}: {e}", dest.display()))?;
            }
        }
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dest, data).map_err(|e| format!("{}: {e}", dest.display()))?;
        written += 1;
    }
    std::fs::write(root.join("VERSION.txt"), tag.trim_start_matches("fork-"))
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{written} files updated to {tag} ({same} already up to date, left as they were). The replaced ones are in {}. The launcher restarts.",
        backup.display()
    ))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| PathBuf::from(p));
    canon(a) == canon(b)
}

#[cfg(test)]
mod tests {
    /// The picker's list: newest version first, a stable release after its own pre-releases,
    /// pre-release numbers in order, and tags with no version left out.
    #[test]
    fn releases_are_listed_newest_first() {
        let tags = ["fork-v1.6.3", "fork-v1.6.4-pre.2", "fork-v1.6.4-pre.10", "fork-v1.6.3-pre.5", "nightly", "fork-v1.6.4"];
        assert_eq!(
            super::newest_first(tags.into_iter()),
            ["fork-v1.6.4", "fork-v1.6.4-pre.10", "fork-v1.6.4-pre.2", "fork-v1.6.3", "fork-v1.6.3-pre.5"]
        );
    }

    #[test]
    fn a_pre_release_sorts_between_the_release_before_and_its_own_stable() {
        use super::newer;
        assert!(newer("fork-v1.6.0-pre.1", "1.5.1"));
        assert!(newer("fork-v1.6.0-pre.2", "1.6.0-pre.1"));
        assert!(newer("fork-v1.6.0", "1.6.0-pre.2"));
        assert!(!newer("fork-v1.6.0-pre.1", "1.6.0"));
        assert!(!newer("fork-v1.5.1", "1.6.0-pre.1"));
        assert!(!newer("fork-v1.5.1", "fork-v1.5.1"));
        assert!(newer("fork-v1.5.1", "fork-v1.5.0"));
        assert!(newer("fork-v1.5.1", ""));
        assert!(!newer("latest", "1.5.0"));
    }

    #[test]
    fn a_security_file_change_counts_what_was_taken_away() {
        let old = b"verify_signature(&sums)?;\r\ncheck_sum(&zip)?;\r\nextract(zip)\r\n";
        let new = b"check_sum(&zip)?;\nextract(zip)\nlog(done)\n";
        let t = super::touched("update.rs", old, new);
        assert_eq!((t.added, t.removed), (1, 1));
        // the same lines with other line ends: unchanged
        let same = super::touched("update.rs", old, b"verify_signature(&sums)?;\ncheck_sum(&zip)?;\nextract(zip)\n");
        assert_eq!((same.added, same.removed), (0, 0));
    }

    #[test]
    fn only_a_release_has_a_tag_to_compare_with() {
        use super::installed_tag;
        assert_eq!(installed_tag("1.5.2").as_deref(), Some("fork-v1.5.2"));
        assert_eq!(installed_tag("1.6.0-pre.2").as_deref(), Some("fork-v1.6.0-pre.2"));
        assert_eq!(installed_tag("fork-v1.5.1").as_deref(), Some("fork-v1.5.1"));
        assert_eq!(installed_tag("20261212-35ad86c"), None);
        assert_eq!(installed_tag(""), None);
    }

    #[test]
    fn only_a_suffixed_version_is_a_pre_release() {
        use super::is_pre_release;
        assert!(is_pre_release("1.6.0-pre.1"));
        assert!(is_pre_release("fork-v1.6.0-pre.2"));
        assert!(!is_pre_release("1.5.2"));
        assert!(!is_pre_release("fork-v1.5.2"));
        assert!(!is_pre_release(""));
    }

    use super::*;

    #[test]
    fn zip_names_give_their_release() {
        assert_eq!(
            tag_of_zip("larp-fork-v1.3.0-windows-nvidia-UPDATE.zip").as_deref(),
            Some("fork-v1.3.0")
        );
        assert_eq!(
            tag_of_zip("larp-fork-v1.10.2-windows-nvidia-FULL.zip").as_deref(),
            Some("fork-v1.10.2")
        );
        assert_eq!(
            tag_of_zip("larp-fork-20261212-abc-windows-nvidia-UPDATE.zip"),
            None
        );
        assert_eq!(tag_of_zip("vodka-win64.zip"), None);
        assert_eq!(
            tag_of_zip("larp-fork-v1.6.0-pre.3-windows-nvidia-UPDATE.zip").as_deref(),
            Some("fork-v1.6.0-pre.3")
        );
        assert_eq!(tag_of_zip("larp-fork-v1.6.0-evil-windows-nvidia-UPDATE.zip"), None);
        assert_eq!(tag_of_zip("larp-fork-v1.6.0-pre.-windows-nvidia-UPDATE.zip"), None);
    }

    #[test]
    fn versions_compare() {
        assert!(newer("fork-v1.3.0", "v1.2.0"));
        assert!(newer("fork-v1.10.0", "fork-v1.9.3"));
        assert!(!newer("fork-v1.2.0", "v1.2.0"));
        assert!(!newer("fork-v1.1.0", "v1.2.0"));
        assert!(newer("fork-v1.2.0", ""));
    }

    #[test]
    fn a_signature_by_another_key_or_of_other_bytes_is_refused() {
        use ed25519_dalek::{Signer, SigningKey};
        let other = SigningKey::from_bytes(&[7; 32]);
        let sums = b"abc  larp-fork-v9-UPDATE.zip\n";
        let sig = crate::util::hex(&other.sign(sums).to_bytes());
        assert!(verify_signature(sums, &sig).is_err());
        assert!(verify_signature(sums, "zz").is_err());
        assert_eq!(
            sum_for("ABC  x.zip\ndef  y.zip\n", "y.zip").as_deref(),
            Some("def")
        );
    }

    /// A message signed with the fork's private key by `larp-sign`: the built-in public key is
    /// its pair, and one changed byte is refused.
    #[test]
    fn the_forks_own_signature_checks() {
        let msg = b"larp-launcher signature test\n";
        let sig = "2cd9ff0753f5cb3536b650218c1099187c20857f36bbc6b58cd94f1eed6481807718c10683f70d1d6e5a4adc77d6927c657f0b6b2c0587ee1f1098da08eea509";
        assert_eq!(verify_signature(msg, sig), Ok(()));
        assert!(verify_signature(b"larp-launcher signature test!", sig).is_err());
    }

    #[test]
    fn a_kept_settings_file_is_written_only_when_missing() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("larp-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("options.ini"), b"mine").unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (name, data) in [("Larp/options.ini", b"theirs".as_slice()), ("Larp/bindings.ini", b"new"), ("Larp/bin/x.txt", b"x")] {
                z.start_file(name, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        extract_into(&dir, buf.into_inner(), "fork-v9.9.9", MORE_BETTER_KEPT).unwrap();
        assert_eq!(std::fs::read(dir.join("options.ini")).unwrap(), b"mine");
        assert_eq!(std::fs::read(dir.join("bindings.ini")).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("bin/x.txt")).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fills a folder with larp-more-better's NVIDIA files from NVIDIA's GitHub (network; run by
    /// hand: `cargo test -p larp-launcher nvidia_files_download -- --ignored`).
    #[test]
    #[ignore = "downloads about 380 MB from NVIDIA's GitHub"]
    fn nvidia_files_download_with_larp_more_betters_hashes() {
        let dir = std::env::temp_dir().join(format!("larp-nvidia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let none = dir.join("no-larpcity");
        let said = fill_nvidia(&none, &dir.join("mb"), &|l| println!("{l}")).unwrap();
        println!("{said}");
        assert!(said.contains("11 downloaded"), "{said}");
        let again = fill_nvidia(&none, &dir.join("mb"), &|_| {}).unwrap();
        assert!(again.contains("11 already there"), "{again}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_more_better_build_goes_beside_the_larpcity_folder() {
        assert_eq!(more_better_dir(Path::new("C:/Games/Larp")), Path::new("C:/Games/LarpMoreBetter"));
    }

    #[test]
    fn an_update_writes_only_the_files_that_changed() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("larp-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/same.txt"), b"same").unwrap();
        std::fs::write(root.join("bin/old.txt"), b"old").unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (n, d) in [
                ("Larp/bin/same.txt", &b"same"[..]),
                ("Larp/bin/old.txt", b"new"),
                ("Larp/bin/added.txt", b"added"),
            ] {
                z.start_file(n, o).unwrap();
                z.write_all(d).unwrap();
            }
            z.finish().unwrap();
        }
        let msg = extract(&root, buf.into_inner(), "fork-v9.9.9").unwrap();
        assert!(
            msg.starts_with("2 files updated to fork-v9.9.9 (1 already up to date"),
            "{msg}"
        );
        assert_eq!(std::fs::read(root.join("bin/old.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(root.join("bin/added.txt")).unwrap(), b"added");
        // The unchanged file was neither rewritten nor backed up; the changed one was backed up.
        let backups: Vec<_> = std::fs::read_dir(root.join("backups"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(backups.len(), 1);
        let b = backups[0].path();
        assert_eq!(std::fs::read(b.join("bin/old.txt")).unwrap(), b"old");
        assert!(!b.join("bin/same.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
