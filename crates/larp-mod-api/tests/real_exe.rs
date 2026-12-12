//! Checks the native scan against the real executable, offline. Ignored by
//! default (it needs the game): run it with the path to your own copy, e.g.
//! `LARP_GAME_EXE=<game folder>\game_scarlett_master.exe cargo test -p larp-mod-api --test real_exe -- --ignored`.

use larp_mod_api::host::natives::{ids, scan};

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

#[test]
#[ignore = "needs the game executable (LARP_GAME_EXE)"]
fn the_scan_binds_the_natives_of_the_real_executable() {
    let Some(path) = std::env::var_os("LARP_GAME_EXE") else { return };
    let file = std::fs::read(path).expect("the executable");
    let pe = u32_at(&file, 0x3c) as usize;
    let sections = u16_at(&file, pe + 6) as usize;
    let optional = pe + 24;
    let first = optional + u16_at(&file, pe + 20) as usize;
    let headers: Vec<(String, u32, u32, u32, u32)> = (0..sections)
        .map(|i| {
            let s = first + i * 40;
            let name = String::from_utf8_lossy(&file[s..s + 8]).trim_end_matches('\0').to_owned();
            (name, u32_at(&file, s + 8), u32_at(&file, s + 12), u32_at(&file, s + 16), u32_at(&file, s + 20))
        })
        .collect();
    let at_rva = |rva: u32| {
        headers.iter().find(|h| rva >= h.2 && rva < h.2 + h.3).map(|h| (h.4 + rva - h.2) as usize).expect("mapped rva")
    };
    let text = headers.iter().find(|h| h.0 == ".text").expect(".text");
    let code = &file[text.4 as usize..(text.4 + text.1.min(text.3)) as usize];
    let (pdata, size) = (u32_at(&file, optional + 112 + 24), u32_at(&file, optional + 112 + 28));
    let p = at_rva(pdata);
    let functions = (0..size as usize / 12).map(|i| (u32_at(&file, p + i * 12), u32_at(&file, p + i * 12 + 4)));
    let found = scan(code, text.2, functions);
    println!("{} natives bound", found.len());
    assert!(found.len() > 6_700, "{} natives", found.len());
    // The NativeDB's handler addresses.
    assert_eq!(found[&ids::PLAYER_PED_ID].begin, 0x450_4480);
    assert_eq!(found[&ids::GET_ENTITY_COORDS].begin, 0x3C0_9D00);
    assert_eq!(found[&ids::VI_CREATE_VEHICLE_ASYNC].begin, 0x4A8_0260);
    // Every bound native the database lists is at the database's address.
    let db: &str = include_str!("../data/nativedb-1.0.2.1.json");
    let mut checked = 0;
    for line in db.split("\"rva\": \"0x").skip(1) {
        let rva = u32::from_str_radix(&line[..line.find('"').unwrap()], 16).unwrap();
        let id_at = line.find("\"id\": \"0x").unwrap() + 9;
        let id = u64::from_str_radix(&line[id_at..id_at + 16], 16).unwrap();
        if let Some(h) = found.get(&id) {
            assert_eq!(h.begin, rva, "native {id:#x}");
            checked += 1;
        }
    }
    println!("{checked} agree with the NativeDB");
    assert!(checked > 6_700);
}
