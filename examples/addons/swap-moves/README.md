# The `swap-moves` Add-on

A small add-on for i386 objects. Its `propose` decodes the built and the reference function
with `rbit.decode`, finds the one adjacent pair of instructions whose swap makes the built
function read as the reference, and proposes `schedule --symbol <name> --order <i,j,...>`.

It proves nothing. The host's checker certifies each proposal before `rbit grind` applies it,
so a swap of two instructions that depend on each other is refused with the checker's reason.
`crates/reprobit/tests/rbit/rewrite.rs` runs this script through `rbit grind` on both cases.

To use it, publish it in a catalog as described in [docs/addons.md](../../../docs/addons.md#publishing).
