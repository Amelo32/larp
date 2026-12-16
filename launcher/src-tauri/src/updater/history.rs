//! Release selection is repeated at install time. The UI supplies a tag, never URLs.
use super::*;
use serde::de::DeserializeOwned;

/// Tags of this build's releases on Amelo32/larp: `vodka-v<VODKA version>-amelo.<n>`
/// (`vodka-v0.7.5-amelo.1`). The same repository's `fork-v*` releases are the
/// LarpCity build and are never offered here.
pub(super) const TAG_PREFIX: &str = "vodka-v";
// The first Amelo32 build: older releases are official VODKA's, on another repository.
const FIRST_PAIRED_BUILD: &str = "0.7.5-amelo.1";

/// The version of one of our release tags, `None` for anything else (official
/// `v0.7.5`, LarpCity `fork-v1.6.3`, non-canonical numbers such as `amelo.01`).
fn stable(tag: &str) -> Option<SemVer> {
    let raw = tag.strip_prefix(TAG_PREFIX)?;
    let version = parse_semver(raw)?;
    let build: u64 = version.pre.strip_prefix("amelo.")?.parse().ok()?;
    let canonical = format!(
        "{}.{}.{}-amelo.{build}",
        version.major, version.minor, version.patch
    );
    (raw == canonical).then_some(version)
}

fn rollback_version(tag: &str) -> Result<SemVer> {
    let version = stable(tag).with_context(|| {
        format!("Choose a release tag such as {TAG_PREFIX}{FIRST_PAIRED_BUILD}")
    })?;
    ensure!(
        version >= parse_semver(FIRST_PAIRED_BUILD).unwrap()
            && version < parse_semver(CURRENT_VERSION).context("Invalid launcher version")?,
        "Choose an older release from {TAG_PREFIX}{FIRST_PAIRED_BUILD} onward"
    );
    Ok(version)
}

pub(super) fn response_text(response: reqwest::blocking::Response, limit: u64) -> Result<String> {
    ensure!(
        allowed_update_url(response.url().as_str()),
        "Unexpected release host"
    );
    let mut text = String::new();
    response.take(limit + 1).read_to_string(&mut text)?;
    ensure!(
        text.len() as u64 <= limit,
        "Release response exceeds size limit"
    );
    Ok(text)
}

fn fetch<T: DeserializeOwned>(source: Source, suffix: &str) -> Result<T> {
    let client = http_client(Duration::from_secs(20))?;
    let mut request = client.get(format!("{}{suffix}", source.api()));
    if source == Source::GitHub {
        request = request
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
    } else {
        request = request.header("Accept", "application/json");
    }
    let name = source.name();
    let response = request
        .send()
        .with_context(|| format!("Checking {name} for releases"))?;
    ensure!(
        response.status().is_success(),
        "{name} returned HTTP {}",
        response.status()
    );
    serde_json::from_str(&response_text(response, 8 * 1024 * 1024)?)
        .with_context(|| format!("Parsing {name} release metadata"))
}

fn info(source: Source, release: GitHubRelease, requested: Option<&str>) -> Result<UpdateInfo> {
    let tag = release.tag_name.as_str();
    ensure!(
        !release.draft && !release.prerelease && stable(tag).is_some(),
        "Expected a stable release"
    );
    if let Some(expected) = requested {
        ensure!(
            tag == expected,
            "Requested {expected}, but {} returned {tag}",
            source.name()
        );
    }
    let page = source.page();
    let release_url = format!("{page}/tag/{tag}");
    ensure!(release.html_url == release_url, "Unexpected release page");
    let asset = |name: &str| -> Result<&GitHubAsset> {
        let mut matches = release
            .assets
            .iter()
            .filter(|a| a.name.eq_ignore_ascii_case(name));
        let file = matches
            .next()
            .with_context(|| format!("{tag} is missing {name}"))?;
        ensure!(
            matches.next().is_none() && file.name == name,
            "Ambiguous release asset {name}"
        );
        ensure!(
            file.browser_download_url == format!("{page}/download/{tag}/{name}"),
            "Unexpected {name} URL for {tag}"
        );
        Ok(file)
    };
    let zip = asset(ASSET_NAME)?;
    let sums = asset(CHECKSUMS_NAME)?;
    ensure!(
        (1..=MAX_RELEASE_ZIP).contains(&zip.size) && (1..=65536).contains(&sums.size),
        "Invalid release asset size"
    );
    let latest_version = tag[TAG_PREFIX.len()..].to_owned();
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name: release
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| tag.to_owned()),
        release_url,
        notes: release.body.unwrap_or_default(),
        asset_url: Some(zip.browser_download_url.clone()),
        asset_size: Some(zip.size),
        checksums_url: Some(sums.browser_download_url.clone()),
        source: source.name().to_owned(),
    })
}

pub(super) fn release(source: Source, tag: Option<&str>) -> Result<UpdateInfo> {
    match tag {
        Some(tag) => {
            ensure!(stable(tag).is_some(), "Invalid release tag");
            info(source, fetch(source, &format!("/tags/{tag}"))?, Some(tag))
        }
        // GitHub's `/latest` is the repository's LarpCity build (`fork-v*`):
        // take the newest complete `vodka-v*` release from the list instead.
        None => newest(source, fetch(source, "?per_page=100")?)
            .with_context(|| format!("No {TAG_PREFIX}* release on {REPO}")),
    }
}

/// The newest complete release of this build among `releases`.
fn newest(source: Source, releases: Vec<GitHubRelease>) -> Option<UpdateInfo> {
    releases
        .into_iter()
        .filter_map(|release| {
            let version = stable(&release.tag_name)?;
            Some((version, info(source, release, None).ok()?))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, info)| info)
}

pub(super) fn rollback(tag: &str) -> Result<UpdateInfo> {
    rollback_version(tag)?;
    release(Source::GitHub, Some(tag)).with_context(|| format!("Could not verify {tag}"))
}

fn eligible(source: Source, releases: Vec<GitHubRelease>) -> Vec<UpdateInfo> {
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        if let Ok(version) = rollback_version(&release.tag_name)
            && let Ok(info) = info(source, release, None)
        {
            versions.entry(version).or_insert(info);
        }
    }
    versions.into_values().rev().collect()
}

fn list(source: Source) -> Result<Vec<UpdateInfo>> {
    Ok(eligible(source, fetch(source, "?per_page=100")?))
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    list(Source::GitHub).context("Could not list releases")
}

// The checksum authenticates the ZIP against the release metadata. Check the
// actual payload as well to catch mislabelled or mixed release artifacts.
pub(super) fn build_stamp(exe: &[u8]) -> Result<&[u8]> {
    ensure!(exe.starts_with(b"MZ"), "Not a VODKA executable");
    let mut stamp = None;
    for (offset, _) in exe.iter().enumerate().filter(|(_, b)| **b == b'V') {
        let Some(id) = exe[offset..]
            .strip_prefix(b"VODKA-BUILD-ID:")
            .and_then(|tail| tail.get(..28))
        else {
            continue;
        };
        if id[..12].iter().all(u8::is_ascii_hexdigit)
            && id[12] == b'-'
            && id[13..27].iter().all(u8::is_ascii_digit)
            && id[27] == b';'
        {
            ensure!(
                stamp.is_none_or(|prev| prev == id),
                "Conflicting VODKA build IDs"
            );
            stamp = Some(id);
        }
    }
    stamp.context("Missing VODKA build ID")
}

// A suffix alone does not prove this is a self-update artifact. The runner
// also carries a build ID, so require the launcher's config filename as well.
pub(super) fn launcher_backup(bytes: &[u8]) -> bool {
    const CONFIG: &[u8] = b"launcher-config.json";
    build_stamp(bytes).is_ok() && bytes.windows(CONFIG.len()).any(|word| word == CONFIG)
}

pub(super) fn verify_pair(tag: &str, core: &[u8], launcher: &[u8]) -> Result<()> {
    rollback_version(tag)?;
    verify_pair_version(tag, core, launcher)
}

/// The launcher and runner come from one build, and the launcher says it is `tag`'s version.
fn verify_pair_version(tag: &str, core: &[u8], launcher: &[u8]) -> Result<()> {
    let version = stable(tag).context("Invalid release tag")?;
    ensure!(
        build_stamp(core)? == build_stamp(launcher)?,
        "Launcher and runner builds do not match"
    );
    // Tauri writes both file and product versions in VS_FIXEDFILEINFO.
    // Include its resource key and padding to avoid matching a stray DWORD.
    let ms =
        u32::from(u16::try_from(version.major)?) << 16 | u32::from(u16::try_from(version.minor)?);
    let ls = u32::from(u16::try_from(version.patch)?) << 16;
    let fixed: Vec<u8> = [0xfeef04bd, 0x10000, ms, ls, ms, ls]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let key = b"V\0S\0_\0V\0E\0R\0S\0I\0O\0N\0_\0I\0N\0F\0O\0\0\0\0\0";
    ensure!(
        launcher.iter().enumerate().any(|(i, byte)| *byte == 0xbd
            && launcher[..i].ends_with(key)
            && launcher[i..].starts_with(&fixed)),
        "Downloaded launcher does not report version {tag}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(source: Source, tag: &str) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag.into(),
            name: None,
            body: None,
            html_url: format!("{}/tag/{tag}", source.page()),
            draft: false,
            prerelease: false,
            assets: [ASSET_NAME, CHECKSUMS_NAME]
                .map(|name| GitHubAsset {
                    name: name.into(),
                    size: 42,
                    browser_download_url: format!("{}/download/{tag}/{name}", source.page()),
                })
                .into(),
        }
    }

    #[test]
    fn accepts_only_canonical_paired_older_versions() {
        for tag in [
            "v0.7.5",
            "0.7.5-amelo.1",
            "fork-v1.6.3",
            "vodka-v0.7.5",
            "vodka-v0.7.5-beta.1",
            "vodka-v0.7.5-amelo.01",
            "vodka-v0.7.5-amelo.x",
            "vodka-v0.7.5-amelo.1+local",
            "vodka-v0.7.5-amelo.1 ",
            "vodka-v0.7.5-amelo.1/../",
            "Vodka-v0.7.5-amelo.1",
            "vodka-v0.7.4-amelo.9",
            "vodka-v999.0.0-amelo.1",
            &format!("{TAG_PREFIX}{CURRENT_VERSION}"),
        ] {
            assert!(rollback_version(tag).is_err(), "{tag}");
        }
        assert!(stable("vodka-v0.7.5-amelo.1").is_some());
        assert!(stable("vodka-v0.7.6-amelo.12").is_some());
    }

    #[test]
    fn our_build_numbers_order_by_value() {
        let v = |t: &str| stable(t).unwrap();
        assert!(v("vodka-v0.7.5-amelo.2") > v("vodka-v0.7.5-amelo.1"));
        assert!(v("vodka-v0.7.5-amelo.10") > v("vodka-v0.7.5-amelo.9"));
        assert!(v("vodka-v0.7.6-amelo.1") > v("vodka-v0.7.5-amelo.10"));
        assert!(is_newer("0.7.5-amelo.1", "0.7.5-amelo.2"));
        assert!(!is_newer("0.7.5-amelo.2", "0.7.5-amelo.1"));
    }

    #[test]
    fn newest_skips_larpcity_official_and_incomplete_releases() {
        let source = Source::GitHub;
        let mut input: Vec<_> = [
            "fork-v1.6.3",
            "vodka-v0.7.5-amelo.1",
            "v0.7.6",
            "vodka-v0.7.5-amelo.3",
            "vodka-v0.7.5-amelo.2",
            "vodka-v0.7.5-amelo.4",
        ]
        .map(|tag| fixture(source, tag))
        .into();
        // A release whose zip is still uploading is not offered.
        input[5].assets.remove(0);
        let latest = newest(source, input).unwrap();
        assert_eq!(latest.latest_version, "0.7.5-amelo.3");
        assert!(newest(source, vec![fixture(source, "fork-v1.6.3")]).is_none());
    }

    #[test]
    fn history_excludes_incomplete_drafts_and_duplicates_and_sorts_numerically() {
        let source = Source::GitHub;
        // The launcher under test is CURRENT_VERSION; history offers older builds only.
        let mut input: Vec<_> = [
            "vodka-v0.7.5-amelo.1",
            "vodka-v0.7.5-amelo.1",
            "fork-v1.6.3",
            "v0.7.4",
            "vodka-v0.7.5-amelo.0",
        ]
        .map(|tag| fixture(source, tag))
        .into();
        input[4].draft = true;
        let older: Vec<_> = eligible(source, input)
            .into_iter()
            .map(|i| i.latest_version)
            .collect();
        if parse_semver(CURRENT_VERSION).unwrap() > parse_semver(FIRST_PAIRED_BUILD).unwrap() {
            assert_eq!(older, ["0.7.5-amelo.1"]);
        } else {
            assert!(older.is_empty());
        }
    }

    #[test]
    fn release_must_match_requested_tag_and_all_urls() {
        let github = Source::GitHub;
        let tag = "vodka-v0.7.5-amelo.1";
        assert!(info(github, fixture(github, tag), Some(tag)).is_ok());
        assert!(info(github, fixture(github, tag), Some("vodka-v0.7.5-amelo.2")).is_err());
        let mut bad = fixture(github, tag);
        bad.assets[1].browser_download_url =
            "https://github.com/skuza-oss/vodka/releases/download/v0.7.5/SHA256SUMS.txt".into();
        assert!(info(github, bad, Some(tag)).is_err());
        let mut dup = fixture(github, tag);
        dup.assets.push(fixture(github, tag).assets.remove(0));
        assert!(info(github, dup, Some(tag)).is_err());
        let mut pre = fixture(github, tag);
        pre.prerelease = true;
        assert!(info(github, pre, Some(tag)).is_err());
    }

    #[test]
    fn launcher_must_match_tag_and_core_stamp() {
        let core = b"MZ...VODKA-BUILD-ID:123456789abc-20261212000000;";
        let mut exe = core.to_vec();
        for c in "VS_VERSION_INFO\0\0".encode_utf16() {
            exe.extend(c.to_le_bytes());
        }
        // Windows version resources hold major.minor.patch: 0.7.5 for 0.7.5-amelo.1.
        for word in [0xfeef04bdu32, 0x10000, 7, 5 << 16, 7, 5 << 16] {
            exe.extend(word.to_le_bytes());
        }
        verify_pair_version("vodka-v0.7.5-amelo.1", core, &exe).unwrap();
        assert!(verify_pair_version("vodka-v0.7.6-amelo.1", core, &exe).is_err());
        exe[20] = b'f';
        assert!(verify_pair_version("vodka-v0.7.5-amelo.1", core, &exe).is_err());
        assert!(build_stamp(b"MZ...VODKA-BUILD-ID:dev;").is_err());
    }

    #[test]
    fn missing_or_null_title_and_notes_use_the_release_tag() {
        let tag = "vodka-v0.7.5-amelo.1";
        for nullable in [false, true] {
            let mut json = serde_json::json!({
                "tag_name": tag, "draft":false, "prerelease":false,
                "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}")
            });
            if nullable {
                json["name"] = serde_json::Value::Null;
                json["body"] = serde_json::Value::Null;
            }
            let mut release: GitHubRelease = serde_json::from_value(json).unwrap();
            release.assets = fixture(Source::GitHub, tag).assets;
            let result = info(Source::GitHub, release, None).unwrap();
            assert_eq!(result.release_name, tag);
            assert_eq!(result.notes, "");
        }
    }

    #[test]
    #[ignore = "Live read-only request to GitHub"]
    fn our_history_is_usable() {
        let history = list(Source::GitHub).unwrap();
        let latest = release(Source::GitHub, None).unwrap();
        println!(
            "{} older releases, latest {}",
            history.len(),
            latest.latest_version
        );
    }
}
