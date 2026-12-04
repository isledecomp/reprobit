# Decoders

ReproBit decodes the instructions of every architecture a catalog compiler or a decomp.me platform targets, each through a maintained decoder crate: x86 in 16-, 32- and 64-bit modes (iced-x86; 16-bit code from MS-DOS OMF objects, which an in-house reader opens), MIPS with the PS1 GTE, PS2 R5900, PSP Allegrex and N64 RSP extensions (rabbitizer), PowerPC with Gekko paired singles and Xenon VMX128 (powerpc), ARM and Thumb (unarm), AArch64 (yaxpeax-arm) and SH-2/SH-4 (yaxpeax-superh). Distance, triage, the permute gate and claims use the same decoded instructions on each.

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

A function whose every instruction differs only in an immediate is a near miss on every architecture DECODE-1 names, x86 included, though most of its bytes differ, and the permute gate lets it through.

Given a reference of four instructions and a build that changes the immediate of each
When the project is triaged
Then the function's reason is `near`

Given the same pair on MIPS
When `rbit permute` runs on the function
Then the gate lets it through with `near` true

## DECODE-5 An OMF Object Gives Its Functions

ReproBit reads an OMF-86 object, the format of the MS-DOS catalog compilers, as code segments (LEDATA and LIDATA bytes per SEGDEF) with the PUBDEF symbols of code segments as functions, and decodes them as 16-bit x86.

Given an OMF object whose `_TEXT` segment of class `CODE` holds two public functions
When it is scored against itself
Then both functions are graded `exact`, each with the bytes from its PUBDEF offset up to the next public offset or the segment's end, and `distance` is 0

## DECODE-6 A Fixup Masks Its Field

Each FIXUPP fixup of a function's bytes is a relocation at its offset, as wide as its location type, so the bytes the linker patches never count as a difference.

Given two OMF objects whose function calls `_g` through a near `call`, and the call's 2-byte field holds different values
When the function is scored
Then its grade is `reloc`, and when the `call` opcode becomes a `jmp` its grade is `different`

## DECODE-7 A Malformed OMF Object Is Refused

An OMF object with a record cut short, a name index past its list, or a fixup before any data record fails with an error that names the OMF object, never a panic.

Given a file that starts as an OMF object and ends inside a record
When it is scored
Then `rbit score` exits with an error that names the OMF object, and no symbol is graded

## DECODE-8 A Step's `isa` Names the Set Its Objects Hold

A compile step's `isa`, one of the names `rbit.decode` takes, such as `rsp`, picks the decoder for that step's objects in score, claim, triage and the permute gate in place of the one the object's header selects, and a project naming no such set is refused.

Given a big-endian MIPS object holding N64 RSP `vadd $v2,$v3,$v4` and a step with `isa = "rsp"`
When the project is scored against a build holding `vadd $v5,$v6,$v4`, and the function is claimed
Then its distance is 5, one instruction with changed registers, and `assembly` shows `vadd` at offset 0004

Given the same step and a build that changes the immediate of three `addiu` before the `vadd`
When the project is triaged and `rbit permute` runs on the function
Then its reason is `near`, and the gate lets it through

Given a step with `isa = "z80"`
When the project is scored
Then `rbit score` fails with an error that names `z80`
