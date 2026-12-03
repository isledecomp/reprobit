//! Declares `reprobit_luau`, the cfg that builds the Lua host on Luau instead of Lua 5.4, and
//! links what `unrar_sys` needs on Windows but does not declare.

fn main() {
    println!("cargo::rustc-check-cfg=cfg(reprobit_luau)");
    // unrar_sys 0.5.8 calls the registry and CryptoAPI (RegOpenKeyExW, CryptGenRandom,
    // OpenProcessToken) without linking advapi32, and std no longer pulls it in.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo::rustc-link-lib=advapi32");
    }
}
