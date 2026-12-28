//! The `[graphics]` rows that stand for groups of `[raw_block]` values:
//! Vehicle detail (car models, GPU time) and Texture distance (video memory).
//!
//! A row sets each raw value it covers that the file does not set itself, so a
//! value set by hand in `[raw_block]` still wins. The launcher removes the
//! covered raw values when the row changes, so the row then takes over.

use crate::toml::LmbDoc;

pub const VEHICLE_DETAIL: &str = "vehicle_detail";
pub const TEXTURE_DISTANCE: &str = "texture_distance";

/// The raw values Vehicle detail sets, as (detail bias, high-detail vehicles).
pub const VEHICLE_KEYS: [&str; 2] = ["vehicle_lod_bias", "vehicle_hd_count"];

/// The texture distance raw values with the game's own value of each. Every
/// one's highest choice is 4 times its own, so the multipliers below stay on
/// the choices of each.
pub const TEXTURE_KEYS: [(&str, f64); 13] = [
    ("tex_lod_scale_global", 1.0),
    ("tex_lod_scale_mat_high", 0.25),
    ("tex_lod_scale_mat_med", 0.5),
    ("tex_lod_scale_mat_low", 1.0),
    ("tex_lod_scale_buildings", 1.0),
    ("tex_lod_scale_objects", 1.0),
    ("tex_lod_scale_hd", 1.0),
    ("tex_lod_scale_orphan_hd", 1.0),
    ("tex_lod_scale_lod", 2.0),
    ("tex_lod_scale_slod1", 4.0),
    ("tex_lod_scale_slod2", 8.0),
    ("tex_lod_scale_slod3", 16.0),
    ("tex_lod_scale_slod4", 32.0),
];

/// Vehicle detail's choices, as (detail bias, high-detail vehicles).
/// `"default"` sets nothing: the game's own (bias 0, 2 vehicles).
fn vehicle(choice: &str) -> Option<(f64, f64)> {
    Some(match choice {
        "low" => (0.5, 1.0),
        "high" => (0.0, 4.0),
        "ultra" => (-0.5, 8.0),
        _ => return None,
    })
}

/// Texture distance's choices, as a multiplier of the game's own distances.
/// `"default"` sets nothing.
fn texture(choice: &str) -> Option<f64> {
    Some(match choice {
        "1.5" => 1.5,
        "2" => 2.0,
        "4" => 4.0,
        _ => return None,
    })
}

/// The `[graphics]` row covering raw value `key`, if any.
pub fn row_of(key: &str) -> Option<&'static str> {
    if VEHICLE_KEYS.contains(&key) {
        Some(VEHICLE_DETAIL)
    } else if TEXTURE_KEYS.iter().any(|(k, _)| *k == key) {
        Some(TEXTURE_DISTANCE)
    } else {
        None
    }
}

/// The raw values the row `row` covers.
pub fn covered(row: &str) -> Vec<&'static str> {
    match row {
        VEHICLE_DETAIL => VEHICLE_KEYS.to_vec(),
        TEXTURE_DISTANCE => TEXTURE_KEYS.iter().map(|(k, _)| *k).collect(),
        _ => Vec::new(),
    }
}

/// The value, as raw choice text, that its row in `doc` gives raw value `key`;
/// `None` when no row covers it or the row is on `"default"`. A value in
/// `[raw_block]` is not looked at here: callers read that first.
pub fn raw_value(doc: &LmbDoc, key: &str) -> Option<String> {
    let row = row_of(key)?;
    let choice = doc.get("graphics", row)?.scalar_text()?.trim().to_ascii_lowercase();
    let value = if row == VEHICLE_DETAIL {
        let (bias, count) = vehicle(&choice)?;
        if key == "vehicle_lod_bias" { bias } else { count }
    } else {
        let own = TEXTURE_KEYS.iter().find(|(k, _)| *k == key)?.1;
        own * texture(&choice)?
    };
    Some(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::RAW_BLOCK_REGISTRY;

    fn doc(text: &str) -> LmbDoc {
        LmbDoc::parse(text)
    }

    #[test]
    fn every_value_a_row_gives_is_one_of_the_raw_choices() {
        for (row, choices) in [(VEHICLE_DETAIL, &["low", "high", "ultra"][..]), (TEXTURE_DISTANCE, &["1.5", "2", "4"][..])] {
            for choice in choices {
                let d = doc(&format!("[graphics]\n{row} = \"{choice}\"\n"));
                for key in covered(row) {
                    let raw = RAW_BLOCK_REGISTRY.iter().find(|raw| raw.key == key).unwrap_or_else(|| panic!("{key} is not a raw value"));
                    let text = raw_value(&d, key).unwrap_or_else(|| panic!("{row} {choice} gives {key} nothing"));
                    let n: f64 = text.parse().unwrap();
                    assert!(
                        raw.choices.iter().any(|c| c.text.parse::<f64>().ok() == Some(n)),
                        "{row} {choice}: {key} = {text} is not one of its choices"
                    );
                }
            }
        }
    }

    #[test]
    fn texture_distance_scales_the_games_own_and_4_is_each_ones_highest() {
        let d = doc("[graphics]\ntexture_distance = \"4\"\n");
        assert_eq!(raw_value(&d, "tex_lod_scale_mat_high").as_deref(), Some("1"));
        assert_eq!(raw_value(&d, "tex_lod_scale_slod4").as_deref(), Some("128"));
        let d = doc("[graphics]\ntexture_distance = \"1.5\"\n");
        assert_eq!(raw_value(&d, "tex_lod_scale_mat_high").as_deref(), Some("0.375"));
        assert_eq!(raw_value(&d, "tex_lod_scale_lod").as_deref(), Some("3"));
        for (key, _) in TEXTURE_KEYS {
            let raw = RAW_BLOCK_REGISTRY.iter().find(|raw| raw.key == key).unwrap();
            let top = raw.choices.iter().filter_map(|c| c.text.parse::<f64>().ok()).fold(f64::MIN, f64::max);
            let four: f64 = raw_value(&doc("[graphics]\ntexture_distance = \"4\"\n"), key).unwrap().parse().unwrap();
            assert_eq!(four, top, "{key}");
        }
    }

    #[test]
    fn vehicle_detail_sets_bias_and_count_together() {
        let d = doc("[graphics]\nvehicle_detail = \"ultra\"\n");
        assert_eq!(raw_value(&d, "vehicle_lod_bias").as_deref(), Some("-0.5"));
        assert_eq!(raw_value(&d, "vehicle_hd_count").as_deref(), Some("8"));
        let d = doc("[graphics]\nvehicle_detail = \"low\"\n");
        assert_eq!(raw_value(&d, "vehicle_lod_bias").as_deref(), Some("0.5"));
        assert_eq!(raw_value(&d, "vehicle_hd_count").as_deref(), Some("1"));
    }

    #[test]
    fn default_or_no_row_sets_nothing() {
        assert_eq!(raw_value(&doc(""), "vehicle_hd_count"), None);
        assert_eq!(raw_value(&doc("[graphics]\nvehicle_detail = \"default\"\n"), "vehicle_hd_count"), None);
        assert_eq!(raw_value(&doc("[graphics]\ntexture_distance = \"default\"\n"), "tex_lod_scale_hd"), None);
        assert_eq!(raw_value(&doc("[graphics]\ntexture_distance = \"4\"\n"), "lighting_quality"), None);
    }
}
