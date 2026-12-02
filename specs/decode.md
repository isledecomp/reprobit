# Decoders

ReproBit decodes the instructions of every architecture a catalog compiler or a decomp.me platform targets, each through a maintained decoder crate: x86 (iced-x86), MIPS with the PS1 GTE, PS2 R5900, PSP Allegrex and N64 RSP extensions (rabbitizer), PowerPC with Gekko paired singles and Xenon VMX128 (powerpc), ARM and Thumb (unarm), AArch64 (yaxpeax-arm) and SH-2/SH-4 (yaxpeax-superh). Distance, triage, the permute gate and claims use the same decoded instructions on each.

## DECODE-1 Distance On Every Architecture

Each graded function of an x86, MIPS, PowerPC, ARM, Thumb, AArch64 or SuperH object carries `distance` and `max_distance`, with the weights SCORE-4 gives x86.

Given a reference function of three instructions on each architecture
When a built function changes one immediate, and another changes one register
Then the first's `distance` is 1, the second's is 5, and `max_distance` is 300

## DECODE-2 A Thumb Function Starts At Its Even Address

A Thumb function's symbol value has bit 0 set; ReproBit reads the function from the even address below it and decodes it as Thumb.

Given an ARM ELF object whose function symbol's value is its offset plus 1
When the function is scored against itself with one immediate changed
Then its `reference_size` is its whole length and its `distance` is 1

## DECODE-3 A Claim Shows Each Architecture's Assembly

A claim's `assembly` lists each reference instruction as text from that architecture's decoder, one line per instruction with its offset, on every architecture DECODE-1 names, x86 included.

Given a project whose reference is a MIPS object holding `addiu $2,$4,1` and `jr $ra`
When a worker claims that function
Then `assembly` holds a line with `addiu` at offset 0000 and one with `jr` at offset 0004

## DECODE-4 Triage And The Permute Gate Count A RISC Near Miss

A function whose every instruction differs only in an immediate is a near miss on every architecture DECODE-1 names, x86 included, though most of its bytes
differ, and the permute gate lets it through.

Given a reference of four instructions and a build that changes the immediate of each
When the project is triaged
Then the function's reason is `near`

Given the same pair on MIPS
When `rbit permute` runs on the function
Then the gate lets it through with `near` true
