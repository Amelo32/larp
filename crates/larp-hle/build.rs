//! Compiles the mod host's exception guard (`src/modhost/guard.c`): calls
//! into SDK mods under `__try`/`__except`. Only a Windows target has it.

fn main() {
    println!("cargo:rerun-if-changed=src/modhost/guard.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    cc::Build::new()
        .file("src/modhost/guard.c")
        .compile("larp_modhost_guard");
}
