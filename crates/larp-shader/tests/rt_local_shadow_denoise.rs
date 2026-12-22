//! RT local shadows' denoiser (CS_DenoiseShadowMaskPoissonDisc and its Packed twin): the
//! `CODE` entries (`src/emit/by_hash/code.rs`) that divide its 3x3 sum by 9.
//!
//! The decoder sees the replaced words as the instructions the entries' comment names, with the
//! branches landing on the tail and back behind the moved add. With `LARP_TEST_DENOISE_CODE`
//! naming a folder of the two programs' code as stored (`<fnv>.bin`, from your own copy of the
//! title), the entries are also applied to the real code: the words they replace must be the
//! ones the comment names (the add, the `s_code_end` padding behind the program's `s_endpgm`),
//! and the patched program must decode through the tail.

use larp_shader::emit::code_key;
use larp_shader::gfx10::{Instruction, decode};

/// One program's patch: the add moved to a tail in the padding.
struct Fix {
    name: &'static str,
    fnv: u64,
    /// The last `v_add_f32 v5, v11, v0` of the sum; the gate lands right behind it.
    add_at: usize,
    /// The tail in the `s_code_end` padding.
    tail: usize,
}

const LEN: usize = 9536;
const ADD: u32 = 0x060a_010b; // v_add_f32 v5, v11, v0
const MUL: u32 = 0x100a_0aff; // v_mul_f32 v5, lit, v5
const NINTH: u32 = 0x3de3_8e39;
const S_CODE_END: u32 = 0xbf9f_0000;
const S_ENDPGM: u32 = 0xbf81_0000;

const FIXES: [Fix; 2] = [
    Fix { name: "CS_DenoiseShadowMaskPoissonDisc", fnv: 0xb4e6_f7a4_f66f_a67a, add_at: 0x2418, tail: 0x24bc },
    Fix { name: "CS_DenoiseShadowMaskPoissonDiscPacked", fnv: 0xc068_29c0_7137_5be2, add_at: 0x23e0, tail: 0x2484 },
];

/// `s_branch` at `at` to `to`.
fn branch(at: usize, to: usize) -> u32 {
    0xbf82_0000 | (((to as i64 - (at as i64 + 4)) / 4) as i16 as u16 as u32)
}

/// The two stretches the table replaces for `f`: (from, words).
fn stretches(f: &Fix) -> [(usize, Vec<u32>); 2] {
    [
        (f.add_at, vec![branch(f.add_at, f.tail)]),
        (f.tail, vec![ADD, MUL, NINTH, branch(f.tail + 12, f.add_at + 4)]),
    ]
}

fn put(code: &mut [u8], at: usize, words: &[u32]) {
    for (i, w) in words.iter().enumerate() {
        code[at + 4 * i..at + 4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
}

fn word(code: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(code[at..at + 4].try_into().unwrap())
}

fn at(list: &[Instruction], offset: usize) -> &Instruction {
    list.iter().find(|i| i.offset == offset).unwrap_or_else(|| panic!("nothing decoded at {offset:#x}"))
}

/// The table holds exactly these entries, so the test is about the words the translator applies.
#[test]
fn the_table_has_the_entries_this_test_checks() {
    let table = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/emit/by_hash/code.rs")).unwrap();
    for f in &FIXES {
        for (from, words) in stretches(f) {
            let words: Vec<String> = words.iter().map(|w| format!("{w:#010x}")).collect();
            let entry = format!(
                "Code {{ len: {LEN}, fnv: {:#018x}, from: {from:#x}, to: {:#x}, every_host: true, words: &[{}] }}",
                f.fnv,
                from + 4 * words.len(),
                words.join(", ")
            );
            assert!(table.contains(&entry), "{}: no entry {entry}", f.name);
        }
    }
}

/// On a stand-in program: the decoder reads the moved add, `v_mul_f32` by the literal 1/9 and
/// the branch back, reached from the add's place, and goes on where the gate lands.
#[test]
fn the_tail_decodes_as_add_times_a_ninth_and_returns_behind_the_add() {
    assert_eq!(f32::from_bits(NINTH), 1.0 / 9.0);
    for f in &FIXES {
        let mut code = vec![0u8; LEN];
        for i in (0..LEN).step_by(4) {
            put(&mut code, i, &[S_CODE_END]);
        }
        put(&mut code, 0, &[branch(0, f.add_at)]);
        put(&mut code, f.add_at + 4, &[S_ENDPGM]);
        for (from, words) in stretches(f) {
            put(&mut code, from, &words);
        }
        let list = decode(&code).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(at(&list, f.add_at).name(), Some("s_branch"), "{}", f.name);
        let add = at(&list, f.tail);
        assert_eq!((add.name(), add.words.as_slice()), (Some("v_add_f32"), &[ADD][..]), "{}", f.name);
        let mul = at(&list, f.tail + 4);
        assert_eq!((mul.name(), mul.words.as_slice()), (Some("v_mul_f32"), &[MUL, NINTH][..]), "{}", f.name);
        assert_eq!(at(&list, f.tail + 12).name(), Some("s_branch"), "{}", f.name);
        // The branch back lands where the gate's lanes join the others.
        assert_eq!(at(&list, f.add_at + 4).name(), Some("s_endpgm"), "{}", f.name);
    }
}

/// The real programs (from your own copy): the entries replace the words the comment names, and
/// the patched program decodes through the tail.
#[test]
fn on_the_real_programs_the_entries_replace_the_add_and_padding_only() {
    let Some(dir) = std::env::var_os("LARP_TEST_DENOISE_CODE") else {
        eprintln!("skipping the real programs: LARP_TEST_DENOISE_CODE unset");
        return;
    };
    for f in &FIXES {
        let path = std::path::Path::new(&dir).join(format!("{:016x}.bin", f.fnv));
        let mut code = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!((code.len(), code_key(&code)), (LEN, f.fnv), "{}: not the program the entries are for", f.name);
        assert_eq!(word(&code, f.add_at), ADD, "{}: the last add of the sum", f.name);
        assert_eq!(word(&code, f.tail - 4), S_ENDPGM, "{}: the tail is behind the program's data", f.name);
        for i in (f.tail..f.tail + 16).step_by(4) {
            assert_eq!(word(&code, i), S_CODE_END, "{}: padding at {i:#x}", f.name);
        }
        let before = decode(&code).unwrap();
        let joined = at(&before, f.add_at + 4).words.clone();
        for (from, words) in stretches(f) {
            put(&mut code, from, &words);
        }
        let after = decode(&code).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(at(&after, f.tail + 4).name(), Some("v_mul_f32"), "{}", f.name);
        assert_eq!(at(&after, f.add_at + 4).words, joined, "{}: the gate's join is unchanged", f.name);
        // Everything decoded before (but the moved add) decodes the same.
        for i in before.iter().filter(|i| i.offset != f.add_at) {
            assert_eq!(&at(&after, i.offset).words, &i.words, "{}: {:#x} changed", f.name, i.offset);
        }
    }
}
