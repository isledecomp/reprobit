# reprobit-cwdemangle

A CodeWarrior C++ symbol demangler, forked in-house from
[cwdemangle](https://github.com/encounter/cwdemangle) 1.0.0 by Luke Street.

The upstream crate returns one joined string. ReproBit's `rbit demangle` needs the class, the
method name, each parameter and the const flag as separate values, so this fork adds
`demangle_parts`, which returns them in a `Demangled`. `demangle` behaves as upstream and is
now `demangle_parts(..).full`. Nothing else in the demangler changed.

Upstream's last release was 1.0.0 on 2024-03-13, and the fix could not wait for one.

## Credit and licence

All the demangling logic is Luke Street's work. Like the 1.0.0 release it was taken from, this
crate is licensed under either of Apache-2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or MIT
([LICENSE-MIT](LICENSE-MIT)), at your option. Both files are upstream's, unchanged.
