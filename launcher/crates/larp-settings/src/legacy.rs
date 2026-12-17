use crate::*;
pub const V06: &str = "v0.6";
pub const V06_V3: &str = "ead8a575bdf093eebcac5c25ad472ee0f60afa03a3f1f166ad5394c10a461217";
pub const V06_ZEN: &str = "f2f7942eaadf93ebff3766ecb63f66a892fa09d91015df725fe75c302378986b";

pub const REQUIREMENT: &str = "This clean-room launcher requires a v0.6.0 runtime install.";

pub fn canonical(tag: &str) -> &str {
    if tag == "v0.6.0"
        || tag == "v0.6.1"
        || tag == "v0.6.2"
        || tag == "v0.6.3"
        || tag.starts_with("v0.6.0-")
        || tag.starts_with("v0.6.1-")
        || tag.starts_with("v0.6.2-")
        || tag.starts_with("v0.6.3-")
        || tag.starts_with("v0.6-")
    {
        V06
    } else {
        tag
    }
}

pub fn identify(version: &str, leaf: &str, sha: &str) -> Option<&'static str> {
    match (canonical(version), leaf, sha) {
        (V06, "larp.exe", V06_V3) => Some("x86-64-v3"),
        (V06, "larp-znver5.exe", V06_ZEN) => Some("znver5"),
        _ => None,
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub release: String,
    pub commit: String,
    pub universal_zip: Option<String>,
    pub files: Map<String>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub key: String,
    pub env: String,
    pub skip: String,
    pub values: Map<String>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    pub source: String,
    pub sha256: String,
    pub launcher: Map<String>,
    pub game: Map<String>,
}
impl Quality {
    // Compile Frontier's wildcard resets once per release. Only preset-owned
    // keys participate, so applying a preset never resets unrelated settings.
    fn complete(presets: &mut Map<Self>) {
        let mut launcher = Map::new();
        let mut game = Map::new();
        for p in presets.values() {
            for key in p.launcher.keys() {
                launcher.insert(key.clone(), String::from("default"));
            }
            for key in p.game.keys() {
                game.insert(key.clone(), String::from("default"));
            }
        }
        for p in presets.values_mut() {
            let mut options = launcher.clone();
            let mut settings = game.clone();
            options.append(&mut p.launcher);
            settings.append(&mut p.game);
            p.launcher = options;
            p.game = settings;
        }
    }

    /// Replace every preset-owned value, including resets for omitted keys.
    pub fn patch(&self, options: &mut Map<String>, game: &mut Map<String>) {
        options.extend(self.launcher.clone());
        game.extend(self.game.clone());
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub sources: Map<String>,
    pub defaults: Map<String>,
    pub inherit: Vec<String>,
    pub options: Map<[String; 2]>,
    pub shipped: Map<String>,
    pub mapping: Vec<Mapping>,
    pub computed: Map<String>,
    pub protocol: String,
    pub title: String,
    pub paths: Map<String>,
}
pub struct Legacy {
    pub quality: Map<Quality>,
    pub index: Index,
    pub catalog: Catalog,
    pub rules: Conflicts,
    pub plan: Plan,
    pub preset: Preset,
}
pub fn load() -> Result<Legacy> {
    load_for(V06)
}
pub fn load_for(release: &str) -> Result<Legacy> {
    let release = canonical(release);
    ensure!(release == V06, REQUIREMENT);
    macro_rules! embedded {
        ($name:literal) => {
            include_bytes!(concat!("../../../compat/v0.6/", $name)).as_slice()
        };
    }
    let signed = embedded!("index.sha256");
    ed25519_dalek::VerifyingKey::from_bytes(embedded!("fixture.pub").try_into()?)?.verify_strict(
        signed,
        &ed25519_dalek::Signature::from_bytes(embedded!("index.sig").try_into()?),
    )?;
    macro_rules! read {
        ($name:literal) => {{
            let b = embedded!($name);
            ensure!(
                std::str::from_utf8(signed)?
                    .lines()
                    .any(|l| l == format!("{}  {}", digest(b), $name))
            );
            parse(b)?
        }};
    }
    let mut quality = read!("quality.json");
    Quality::complete(&mut quality);
    let mut index: Index = read!("manifest.json");
    let catalog: Catalog = read!("settings-schema.json");
    ensure!(index.release == V06 && catalog.release == V06);
    let (v3, zen) = (V06_V3, V06_ZEN);
    ensure!(v3 != zen && hash(v3) && hash(zen));
    for (path, token, pin) in [
        ("bin/larp.exe", "V06_V3", v3),
        ("bin/larp-znver5.exe", "V06_ZEN", zen),
    ] {
        let slot = index.files.get_mut(path).context("missing v0.6 pin")?;
        ensure!(slot == token);
        *slot = pin.into();
    }
    let legacy = Legacy {
        quality,
        index,
        catalog,
        rules: read!("conflicts.json"),
        plan: read!("launch-plan.json"),
        preset: read!("preset.json"),
    };
    let c = &legacy.catalog;
    ensure!(
        c.release == release
            && legacy.index.commit == c.commit
            && legacy.index.release == c.release
            && legacy
                .index
                .files
                .get("bin/larp.exe")
                .is_some_and(|v| identify(release, "larp.exe", v).is_some())
            && legacy
                .index
                .files
                .get("bin/larp-znver5.exe")
                .is_some_and(|v| identify(release, "larp-znver5.exe", v).is_some())
    );
    c.validate()?;
    c.rules(&legacy.rules)?;
    c.preset(&legacy.preset)?;
    Ok(legacy)
}
#[test]
fn quality_targets() {
    let l = load().unwrap();
    assert_eq!(l.quality.len(), 6);
    for (label, console, res, rate, scale) in [
        ("Low-End PC", "s", "1920x1080", "30", "performance"),
        ("Series S (XSS)", "s", "2560x1440", "unlimited", "balanced"),
        ("Series X (XSX)", "x", "2560x1440", "unlimited", "quality"),
        ("PS5 Pro", "x", "default", "unlimited", "quality"),
        ("Cinematic", "x", "3840x2160", "unlimited", "balanced"),
    ] {
        let p = &l.quality[label];
        let mut o = Map::new();
        let mut g = Map::from([("sync_interval".into(), "1".into())]);
        p.patch(&mut o, &mut g);
        assert_eq!(o["_console"], console);
        assert_eq!(g["resolution"], res);
        assert_eq!(g["frame_rate"], rate);
        assert_eq!(g["upscaler_mode"], scale);
        assert_eq!(
            g["sync_interval"],
            if label == "Cinematic" { "2" } else { "default" }
        );
        assert!(!g.contains_key("desired_fps") && !g.contains_key("*") && !o.contains_key("*"));
    }
}

#[test]
fn cinematic_to_low_end_resets_both_layers() {
    let l = load().unwrap();
    let low = &l.quality["Low-End PC"];
    let mut clean = (Map::new(), Map::new());
    low.patch(&mut clean.0, &mut clean.1);
    let mut switched = (Map::new(), Map::new());
    l.quality["Cinematic"].patch(&mut switched.0, &mut switched.1);
    assert_eq!(switched.1["tex_lod_scale_global"], "4");
    assert_eq!(switched.1["bvh_quality"], "ultra+");
    low.patch(&mut switched.0, &mut switched.1);
    assert_eq!(switched, clean);
    assert_eq!(switched.1["tex_lod_scale_global"], "default");
    assert_eq!(switched.1["bvh_quality"], "default");

    let mut options = Map::from([
        ("bindings".into(), "custom".into()),
        ("game_path".into(), "custom".into()),
    ]);
    let mut game = Map::from([
        ("hdr".into(), "on".into()),
        ("save_slot".into(), "2".into()),
    ]);
    for p in l.quality.values() {
        p.patch(&mut options, &mut game);
        assert_eq!(options["bindings"], "custom");
        assert_eq!(options["game_path"], "custom");
        assert_eq!(game["hdr"], "on");
        assert_eq!(game["save_slot"], "2");
    }
}
