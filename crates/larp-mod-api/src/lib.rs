//! larp's mod SDK: the stable C ABI (`abi`, mirrored by
//! `include/larp_mod.h`), the host's game-free logic (`host`), and a safe
//! Rust wrapper for mods (`guest`). See `docs/mod-sdk/design.md`.

pub mod abi;
pub mod hash;
#[cfg(feature = "guest")]
pub mod call;
#[cfg(feature = "guest")]
pub mod guest;
#[cfg(feature = "guest")]
pub mod natives;
pub mod host;

/// The C header, for tools that write it out beside a mod's sources.
pub const HEADER: &str = include_str!("../include/larp_mod.h");

#[cfg(test)]
mod header_tests {
    use super::*;

    /// The `LarpApi` entries of the header, in order.
    fn header_entries() -> Vec<String> {
        let start = HEADER
            .find("typedef struct LarpApi {")
            .expect("LarpApi in the header");
        let body = &HEADER[start..];
        let body = &body[..body.find("} LarpApi;").expect("end of LarpApi")];
        body.lines()
            .filter_map(|l| {
                let l = l.trim();
                let open = l.find("(*")?;
                let close = l[open..].find(')')? + open;
                Some(l[open + 2..close].to_owned())
            })
            .collect()
    }

    #[test]
    fn the_header_lists_the_api_entries_in_the_abis_order() {
        assert_eq!(header_entries(), abi::API_FIELDS);
    }

    #[test]
    fn the_header_states_the_abis_version_and_codes() {
        let define = |name: &str| {
            let at = HEADER
                .find(&format!("#define {name} "))
                .unwrap_or_else(|| panic!("{name}"));
            HEADER[at..]
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(2)
                .unwrap()
                .to_owned()
        };
        assert_eq!(define("LARP_MOD_ABI_MAJOR"), abi::ABI_MAJOR.to_string());
        assert_eq!(define("LARP_MOD_ABI_MINOR"), abi::ABI_MINOR.to_string());
        assert_eq!(
            define("LARP_ERR_UNAVAILABLE"),
            format!("({})", abi::ERR_UNAVAILABLE)
        );
        assert_eq!(
            define("LARP_EVENT_RELOADED"),
            abi::EVENT_RELOADED.to_string()
        );
        assert_eq!(
            define("LARP_PAD_RIGHT_STICK"),
            format!("{:#x}", abi::pad::RIGHT_STICK)
        );
        assert!(HEADER.contains(abi::ENTRY_POINT));
    }
}
