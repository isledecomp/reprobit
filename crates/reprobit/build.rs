//! Declares `reprobit_luau`, the cfg that builds the Lua host on Luau instead of Lua 5.4.

fn main() {
    println!("cargo::rustc-check-cfg=cfg(reprobit_luau)");
}
