//! Saves from another build: find that build's saves folder, sum it up, and copy it and the
//! `storage` folder beside it in place of this one's, keeping this one's as a backup.
//!
//! The layout is the layer's (`larp_hle::modules::xgamesave`): `saves\<user>\<configuration>\
//! <container>\v<N>\`, the highest committed `v<N>` being the container. The layer converts
//! containers of older builds when it opens them, so a copy is all an import needs. A version
//! still being written (`v<N>.new`) is not copied: the layer removes such leftovers anyway.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::paths::TITLE;

/// The only user's folder under `saves`: `larp_hle::modules::xuser::XUID` as 16 hex digits.
pub const USER: &str = "0009000000000001";

/// What a saves folder holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub containers: usize,
    pub bytes: u64,
    pub newest: Option<SystemTime>,
}

impl Summary {
    /// "8 saves (12.3 MB), last saved 2 days ago".
    pub fn text(&self) -> String {
        if self.containers == 0 {
            return "no saves".to_owned();
        }
        let when = match self.newest.and_then(|t| t.elapsed().ok()) {
            Some(age) => match age.as_secs() / 86_400 {
                0 => "today".to_owned(),
                1 => "yesterday".to_owned(),
                n => format!("{n} days ago"),
            },
            None => "at an unknown time".to_owned(),
        };
        format!(
            "{} save{} ({:.1} MB), last saved {when}",
            self.containers,
            if self.containers == 1 { "" } else { "s" },
            self.bytes as f64 / 1_048_576.0
        )
    }
}

fn is_user(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_version(name: &str) -> bool {
    name.strip_prefix('v')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = read
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort();
    out
}

fn bytes_in(dir: &Path) -> u64 {
    let Ok(read) = std::fs::read_dir(dir) else {
        return 0;
    };
    read.filter_map(Result::ok)
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => bytes_in(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// The blob files of a container in the old layout: files in the container's own folder, its
/// `.display` file left out.
fn old_blobs(container: &Path) -> Vec<std::fs::Metadata> {
    let Ok(read) = std::fs::read_dir(container) else {
        return Vec::new();
    };
    read.filter_map(Result::ok)
        .filter(|e| e.file_name() != ".display")
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .collect()
}

/// The saves in `saves`: the containers with a committed version, in every user's folder, and the
/// containers of the old layout that VIctory, FoxHound, Darner and older builds of the layer write
/// (a folder whose name has no `~`, holding the blobs as files; the layer moves such a container
/// into a committed version when it opens it, `larp_hle::modules::xgamesave`).
pub fn summary(saves: &Path) -> Summary {
    let mut s = Summary::default();
    for (user, user_dir) in subdirs(saves) {
        if !is_user(&user) {
            continue;
        }
        for (_, config_dir) in subdirs(&user_dir) {
            for (name, container) in subdirs(&config_dir) {
                let versions: Vec<_> = subdirs(&container)
                    .into_iter()
                    .filter(|(n, _)| is_version(n))
                    .collect();
                if versions.is_empty() {
                    let blobs = if name.contains('~') { Vec::new() } else { old_blobs(&container) };
                    if blobs.is_empty() {
                        continue;
                    }
                    s.containers += 1;
                    s.bytes += blobs.iter().map(std::fs::Metadata::len).sum::<u64>();
                    for t in blobs.iter().filter_map(|m| m.modified().ok()) {
                        s.newest = Some(s.newest.map_or(t, |n| n.max(t)));
                    }
                    continue;
                }
                s.containers += 1;
                s.bytes += bytes_in(&container);
                for (_, v) in versions {
                    if let Ok(t) = std::fs::metadata(&v).and_then(|m| m.modified()) {
                        s.newest = Some(s.newest.map_or(t, |n| n.max(t)));
                    }
                }
            }
        }
    }
    s
}

/// The saves folder in or under `dir`, a folder as the player picks it: the saves folder itself,
/// the title's data folder, the data folder, a build's folder, or the folder above it. Else a
/// short search (4 levels, a bounded number of folders) for a `<title>\saves` with saves in it.
pub fn find_in(dir: &Path) -> Option<PathBuf> {
    let candidates = [
        dir.to_path_buf(),
        dir.join("saves"),
        dir.join(TITLE).join("saves"),
        dir.join("data").join(TITLE).join("saves"),
        dir.join("Larp").join("data").join(TITLE).join("saves"),
        dir.join("larp").join("data").join(TITLE).join("saves"),
    ];
    if let Some(found) = candidates.into_iter().find(|c| summary(c).containers > 0) {
        return Some(found);
    }
    let mut queue = vec![(dir.to_path_buf(), 0)];
    let mut visited = 0;
    while let Some((d, depth)) = queue.pop() {
        visited += 1;
        if visited > 3000 {
            break;
        }
        for (name, sub) in subdirs(&d) {
            // A title folder without saves can hold another (`7952987A\7952987A\saves`).
            if name.eq_ignore_ascii_case(TITLE) && summary(&sub.join("saves")).containers > 0 {
                return Some(sub.join("saves"));
            }
            if depth < 4 {
                queue.push((sub, depth + 1));
            }
        }
    }
    None
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Saves of other builds found without asking: the builds in folders beside this one (`root`,
/// the Larp folder), each with its own `data\<title>\saves`, and the default data folders of
/// LarpCity (builds started without `LARP_DATA_DIR`), Darner and VIctory / FoxHound, as the
/// save guide (`docs/setup-and-quickstart.md`, section 4) lists them.
pub fn other_builds(root: &Path, own: &Path) -> Vec<(String, PathBuf)> {
    let mut out = beside(root, own);
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        for (folder, label) in [
            ("larp", "Other builds (LarpCity's default data folder)"),
            ("darner", "Darner"),
            ("victory", "VIctory / FoxHound"),
            ("revictory", "ReVIctory"),
        ] {
            let saves = PathBuf::from(&local)
                .join(folder)
                .join("data")
                .join(TITLE)
                .join("saves");
            if !same(&saves, own) && summary(&saves).containers > 0 {
                out.push((label.to_owned(), saves));
            }
        }
    }
    // A VIctory build told where its data lies (`VICTORY_DATA_DIR`, as its launch scripts set it).
    if let Some(dir) = std::env::var_os("VICTORY_DATA_DIR").filter(|d| !d.is_empty()) {
        let saves = PathBuf::from(dir).join(TITLE).join("saves");
        if !same(&saves, own) && !out.iter().any(|(_, s)| same(s, &saves)) && summary(&saves).containers > 0 {
            out.push(("VIctory (its VICTORY_DATA_DIR)".to_owned(), saves));
        }
    }
    out
}

/// The builds in folders beside `root` with saves of their own (not `own`).
fn beside(root: &Path, own: &Path) -> Vec<(String, PathBuf)> {
    let Some(parent) = root.parent() else {
        return Vec::new();
    };
    subdirs(parent)
        .into_iter()
        .filter(|(_, dir)| !same(dir, root))
        .map(|(name, dir)| (name, dir.join("data").join(TITLE).join("saves")))
        .filter(|(_, saves)| !same(saves, own) && summary(saves).containers > 0)
        .map(|(name, saves)| (format!("{name} (a build beside this one)"), saves))
        .collect()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        let t = e.file_type()?;
        if t.is_dir() {
            if name.to_string_lossy().ends_with(".new") {
                continue;
            }
            copy_dir(&e.path(), &to.join(&name))?;
        } else if t.is_file() {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

fn move_back(moved: &[(PathBuf, PathBuf)]) {
    for (from, to) in moved.iter().rev() {
        let _ = std::fs::rename(to, from);
    }
}

/// Copies the save in `from` (another build's saves folder) and the `storage` folder beside it in
/// place of this build's, in the title's data folder `to` (`data\<title>`), as the save guide
/// says: both folders or none. They are copied first into `import.tmp` in `to`; then this build's
/// `saves` and `storage` move to `backups\<stamp>` (outside the title's folder) and the copies
/// take their place. When `from` has one user's folder under another id (another build's user),
/// it becomes [`USER`]. The other build's folders are only read. Returns what was done.
pub fn import(from: &Path, to: &Path, backups: &Path, stamp: &str) -> Result<String, String> {
    let from_title = from
        .parent()
        .ok_or("the saves folder has no parent folder")?;
    if same(from_title, to) {
        return Err("That is this build's own saves folder.".to_owned());
    }
    let found = summary(from);
    if found.containers == 0 {
        return Err(format!("No saves in {}.", from.display()));
    }
    let from_storage = from_title.join("storage");
    if !from_storage.is_dir() {
        return Err(format!(
            "{} has no storage folder beside its saves folder. A save is both folders, so nothing was copied.",
            from_title.display()
        ));
    }
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let staging = to.join("import.tmp");
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    }
    let users: Vec<_> = subdirs(from)
        .into_iter()
        .filter(|(n, _)| is_user(n))
        .collect();
    let single = users.len() == 1;
    let mut copies: Vec<(PathBuf, PathBuf)> = users
        .iter()
        .map(|(name, dir)| {
            let as_name = if single { USER } else { name.as_str() };
            (dir.clone(), staging.join("saves").join(as_name))
        })
        .collect();
    copies.push((from_storage, staging.join("storage")));
    for (src, dest) in &copies {
        if let Err(e) = copy_dir(src, dest) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("copying {}: {e}", src.display()));
        }
    }
    let backup = backups.join(stamp);
    let mut moved = Vec::new();
    for name in ["saves", "storage"] {
        let current = to.join(name);
        if !current.exists() {
            continue;
        }
        let keep = backup.join(name);
        let made = std::fs::create_dir_all(&backup).and_then(|()| std::fs::rename(&current, &keep));
        if let Err(e) = made {
            move_back(&moved);
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!(
                "{}: {e} (is the game still running?)",
                current.display()
            ));
        }
        moved.push((current, keep));
    }
    let mut placed: Vec<(PathBuf, PathBuf)> = Vec::new();
    for name in ["saves", "storage"] {
        if let Err(e) = std::fs::rename(staging.join(name), to.join(name)) {
            for (tmp, dest) in placed.iter().rev() {
                let _ = std::fs::rename(dest, tmp);
            }
            move_back(&moved);
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("{}: {e}", to.join(name).display()));
        }
        placed.push((staging.join(name), to.join(name)));
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(if moved.is_empty() {
        format!("Imported {}.", found.text())
    } else {
        format!(
            "Imported {}. Your previous saves are kept in {}.",
            found.text(),
            backup.display()
        )
    })
}

/// The newest write time of a file under `dir` (a copy keeps a file's write time, so a save
/// copied between builds keeps the time it was saved).
fn newest_file(dir: &Path) -> Option<SystemTime> {
    let mut newest = None;
    let Ok(read) = std::fs::read_dir(dir) else { return None };
    for e in read.filter_map(Result::ok) {
        let t = match e.file_type() {
            Ok(t) if t.is_dir() => newest_file(&e.path()),
            Ok(t) if t.is_file() => e.metadata().and_then(|m| m.modified()).ok(),
            _ => None,
        };
        if let Some(t) = t {
            newest = Some(newest.map_or(t, |n: SystemTime| n.max(t)));
        }
    }
    newest
}

/// Before a build starts (its title data folder `own`), the saves of the other build (title data
/// folder `other`) when they were written later: imported with [`import`] (saves and storage, this
/// build's kept in `backups`). `None` when this build's saves are as new or newer, or the other
/// has none. So LarpCity and larp-more-better play on with the last game saved in either.
pub fn sync_newer(own: &Path, other: &Path, backups: &Path, stamp: &str) -> Result<Option<String>, String> {
    let theirs = other.join("saves");
    if summary(&theirs).containers == 0 {
        return Ok(None);
    }
    let Some(their_time) = newest_file(&theirs) else { return Ok(None) };
    let mine = own.join("saves");
    if summary(&mine).containers > 0 && newest_file(&mine).is_some_and(|t| t >= their_time) {
        return Ok(None);
    }
    import(&theirs, own, backups, stamp).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_saved_last_is_taken_and_a_copy_does_not_bounce_back() {
        let base = scratch("sync");
        let (a, b, bk) = (base.join("a"), base.join("b"), base.join("bk"));
        let put = |title: &Path, v: &str, text: &str| {
            let dir = title.join("saves").join(USER).join("cfg").join("Player~1").join(v);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("0"), text).unwrap();
            std::fs::create_dir_all(title.join("storage")).unwrap();
        };
        put(&a, "v1", "old");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        put(&b, "v2", "new");
        // b saved last: a takes b's, keeping its own in the backups.
        assert!(sync_newer(&a, &b, &bk, "s1").unwrap().is_some());
        let got = std::fs::read_to_string(a.join("saves").join(USER).join("cfg/Player~1/v2/0")).unwrap();
        assert_eq!(got, "new");
        assert!(bk.join("s1").join("saves").exists());
        // Now the same in both: nothing either way.
        assert!(sync_newer(&b, &a, &bk, "s2").unwrap().is_none());
        assert!(sync_newer(&a, &b, &bk, "s3").unwrap().is_none());
        // A build with no saves takes nothing from an empty one.
        assert!(sync_newer(&base.join("c"), &base.join("d"), &bk, "s4").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A container `name` with committed version `v` (two blobs) under `saves\<user>\default`.
    fn container(saves: &Path, user: &str, name: &str, v: u32) {
        let dir = saves
            .join(user)
            .join("default")
            .join(name)
            .join(format!("v{v}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest"), name).unwrap();
        std::fs::write(dir.join("0"), b"abcd").unwrap();
        std::fs::write(dir.join("1"), b"ef").unwrap();
    }

    /// VIctory's layout (the blobs as files in a container folder without `~`, a `.display` file)
    /// counts as saves, so its saves are found and imported; an empty folder of that kind does not.
    #[test]
    fn summary_counts_old_layout_containers() {
        let saves = scratch("old-layout");
        let config = saves.join(USER).join("default");
        let old = config.join("Player");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(".display"), "Player").unwrap();
        std::fs::write(old.join("Data"), b"abcdef").unwrap();
        std::fs::create_dir_all(config.join("Empty")).unwrap();
        std::fs::write(config.join("Empty").join(".display"), "Empty").unwrap();
        let s = summary(&saves);
        assert_eq!(s.containers, 1);
        assert_eq!(s.bytes, 6);
        assert!(s.newest.is_some());
        // Found from the folder a player picks above it.
        assert_eq!(find_in(&saves), Some(saves.clone()));
        std::fs::remove_dir_all(&saves).unwrap();
    }

    #[test]
    fn summary_counts_committed_containers_only() {
        let saves = scratch("summary");
        container(&saves, USER, "Player~1", 94);
        container(&saves, USER, "SARC0000~2", 9);
        std::fs::create_dir_all(
            saves
                .join(USER)
                .join("default")
                .join("Empty~3")
                .join("v1.new"),
        )
        .unwrap();
        std::fs::create_dir_all(saves.join("not-a-user")).unwrap();
        let s = summary(&saves);
        assert_eq!(s.containers, 2);
        assert_eq!(
            s.bytes,
            "Player~1".len() as u64 + "SARC0000~2".len() as u64 + 12
        );
        assert!(s.newest.is_some());
        assert!(s.text().starts_with("2 saves ("));
        assert!(s.text().ends_with("last saved today"));
        assert_eq!(summary(&saves.join("missing")).text(), "no saves");
        std::fs::remove_dir_all(&saves).unwrap();
    }

    #[test]
    fn finds_saves_from_a_build_folder_and_below() {
        let root = scratch("find");
        let build = root.join("OtherBuild");
        let saves = build.join("data").join(TITLE).join("saves");
        container(&saves, USER, "Player~1", 3);
        assert_eq!(find_in(&build), Some(saves.clone()));
        assert_eq!(find_in(&root), Some(saves.clone()));
        assert_eq!(find_in(&saves), Some(saves.clone()));
        // Deeper than the fixed places: found by the search.
        let deep = root.join("a").join("b").join(TITLE).join("saves");
        container(&deep, USER, "Player~1", 1);
        assert_eq!(find_in(&root.join("a")), Some(deep));
        assert_eq!(find_in(&root.join("missing")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_keeps_the_old_saves_and_takes_the_other_users_saves_as_ours() {
        let root = scratch("import");
        let from = root.join("other").join(TITLE).join("saves");
        container(&from, "000900000000ABCD", "Player~1", 7);
        std::fs::create_dir_all(
            from.join("000900000000ABCD")
                .join("default")
                .join("Player~1")
                .join("v8.new"),
        )
        .unwrap();
        let from_storage = root
            .join("other")
            .join(TITLE)
            .join("storage")
            .join("settings");
        std::fs::create_dir_all(&from_storage).unwrap();
        std::fs::write(from_storage.join("theirs"), b"x").unwrap();
        let to = root.join("ours").join("data").join(TITLE);
        container(&to.join("saves"), USER, "Player~1", 2);
        std::fs::create_dir_all(to.join("storage").join("settings")).unwrap();
        std::fs::write(to.join("storage").join("settings").join("ours"), b"y").unwrap();
        std::fs::write(to.join("settings.ini"), b"kept").unwrap();
        let backups = root.join("ours").join("data").join("save-backups");

        let said = import(&from, &to, &backups, "20261212-120000").unwrap();
        assert!(said.starts_with("Imported 1 save ("), "{said}");
        let player = to.join("saves").join(USER).join("default").join("Player~1");
        assert_eq!(std::fs::read(player.join("v7").join("0")).unwrap(), b"abcd");
        assert!(!player.join("v8.new").exists());
        assert!(!to.join("saves").join("000900000000ABCD").exists());
        assert!(to.join("storage").join("settings").join("theirs").is_file());
        assert!(!to.join("storage").join("settings").join("ours").exists());
        assert_eq!(std::fs::read(to.join("settings.ini")).unwrap(), b"kept");
        let kept = backups.join("20261212-120000");
        assert!(
            kept.join("saves")
                .join(USER)
                .join("default")
                .join("Player~1")
                .join("v2")
                .is_dir()
        );
        assert!(kept.join("storage").join("settings").join("ours").is_file());
        assert!(!to.join("import.tmp").exists());
        // The source is left as it was.
        assert_eq!(summary(&from).containers, 1);
        assert!(from_storage.join("theirs").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_into_a_build_with_no_saves_yet() {
        let root = scratch("fresh");
        let from = root.join("other").join("saves");
        container(&from, USER, "Player~1", 1);
        std::fs::create_dir_all(root.join("other").join("storage")).unwrap();
        let to = root.join("ours");
        let said = import(&from, &to, &root.join("backups"), "x").unwrap();
        assert!(
            said.starts_with("Imported 1 save") && !said.contains("kept"),
            "{said}"
        );
        assert_eq!(summary(&to.join("saves")).containers, 1);
        assert!(to.join("storage").is_dir());
        assert!(!root.join("backups").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_needs_the_storage_folder_too() {
        let root = scratch("nostorage");
        let from = root.join("other").join("saves");
        container(&from, USER, "Player~1", 1);
        let to = root.join("ours");
        container(&to.join("saves"), USER, "Mine~1", 1);
        let err = import(&from, &to, &root.join("backups"), "x").unwrap_err();
        assert!(err.contains("no storage folder"), "{err}");
        assert!(
            to.join("saves")
                .join(USER)
                .join("default")
                .join("Mine~1")
                .is_dir()
        );
        assert!(!to.join("import.tmp").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn lists_the_builds_beside_this_one_with_saves() {
        let root = scratch("beside");
        let ours = root.join("Larp");
        let own = ours.join("data").join(TITLE).join("saves");
        container(&own, USER, "Player~1", 1);
        container(
            &root.join("Vodka").join("data").join(TITLE).join("saves"),
            USER,
            "Player~1",
            4,
        );
        std::fs::create_dir_all(root.join("Empty").join("data").join(TITLE).join("saves")).unwrap();
        let found = beside(&ours, &own);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, "Vodka (a build beside this one)");
        assert_eq!(
            found[0].1,
            root.join("Vodka").join("data").join(TITLE).join("saves")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn import_refuses_its_own_folder_and_an_empty_one() {
        let root = scratch("refuse");
        let to = root.join(TITLE);
        container(&to.join("saves"), USER, "Player~1", 1);
        std::fs::create_dir_all(to.join("storage")).unwrap();
        let backups = root.join("backups");
        let err = import(&to.join("saves"), &to, &backups, "x").unwrap_err();
        assert!(err.contains("own saves"), "{err}");
        let err = import(&root.join("empty").join("saves"), &to, &backups, "x").unwrap_err();
        assert!(err.starts_with("No saves"), "{err}");
        assert_eq!(summary(&to.join("saves")).containers, 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_the_inner_title_folder_of_a_nested_copy() {
        let root = scratch("nested");
        let inner = root.join(TITLE).join(TITLE).join("saves");
        container(&inner, USER, "Player~1", 1);
        assert_eq!(find_in(&root), Some(inner));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
