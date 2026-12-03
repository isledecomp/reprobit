# CodeWarrior mwccps2 Patterns

Each line maps an assembly pattern in the reference to the C++ spelling that produces it under `mwccps2` (PS2 MIPS, C++, `-O4`). These come from matching one PS2 game; test each against your build before you trust it.

## Booleans and Compares

- `daddiu r,$zero,1` for a flag is a `bool` local; `int`, pointer and `long` give `addiu`, and `f == 0` adds `andi 0xFF`.
- A callee tested with a bare `beqz v0` or masked with `& 0xFF` returns `bool`; write `if (F())`, as `!= 0` adds `andi`.
- Unsigned `sltu v0,$zero,x; xori 1` is `bool b = !(x > 0); if (!b)`; `x == 0` gives `xor`/`sltiu`.
- `slti $at,x,N; bnez $at` is `x > N-1`; `x >= N` uses an ordinary register.
- `sltu $at,end,x` is `x <= end`; `end >= x` uses `$v0`.
- `a1 = 0; movz a1,one,p` is `f(p ? false : true)`.

## Integers

- `dsll32 r,r,N; dsrl32 r,r,N` is a plain mask: `x & 0xFFFFFF` for N = 8.
- `bgez x` with `sra` in its slot, then `addiu x,2^N-1; sra`, is signed `x / 2^N`.
- A byte store of `addiu t,zero,0x80` (not `-0x80`) writes an `unsigned char` member; retype it.
- `lq`/`sq` pairs outside the save area are `*(u_long128 *)dst = *(u_long128 *)src`.
- `pcpyld v0,v0,$zero` puts a value in the high half: a 128-bit literal; a `ULL` literal fills the low half.

## Floats

- `c.eq.s $f1,$f0` with the loaded value first is a bare `if (f)`; `f != 0.0f` puts the zero first.
- `x *= -1.0f` gives `mul.s x,x,c`; `x = x * -1.0f` gives `mul.s x,c,x`. A constant order that is otherwise wrong takes `float fK = -1.0f;`.
- `mula.s`/`madd.s`/`msub.s` come from one sum-of-products expression; a temporary per product gives `mul.s` + `add.s`.
- One `abs.s` is the intrinsic `__s_abs(f)`; `fabsf` and a ternary give a call or a branch.
- `fptodp`, `_dpfgt` and other soft-double calls are C `double` arithmetic; never call them by hand.
- `c.le.s` against 2147483648.0f, `sub.s`, `cvt.w.s`, `or 0x80000000` is `(unsigned int)f`.
- A float passed to a `char` parameter converts without `dsll32/dsra32`; `(char)(int)f` adds them.

## Calls and Arguments

- Arguments loaded out of order take a raw read on the later one: `*(unsigned int *)((char *)this + 0x328)`. A signedness cast on one argument also moves its load.
- Values in `t0`..`t3` before `printf` are variadic arguments past `a3`: one per `%` specifier.
- MW inlines `abs()`; a block-scope `int abs(int);` keeps a libc call.
- A callee's return type and arity follow its own assembly and mangled name; a wrong one shifts registers.
- `lw t9,0(a0); lw t9,N(t9); jalr t9` is a virtual call to virtual `(N - 8) / 4` in declaration order.
- A member that never reads `a0` is `static`.
- An already-mangled name declared without `extern "C"` is mangled again.

## Control Flow

- A compare-chain `switch` tests cases in reverse source order and lays out bodies in source order.
- `beq B; beq A; b skip` is `switch (x) { case A: case B: ... }`.
- `bnez` into the body plus an unthreaded `b` to the epilogue is `if (!a || !b) { return; } body;`.
- `beqz` to the epilogue with `daddu v0,zero` in its slot wraps the body: `if (a || b) { ... } return 0;`.
- A `nop` exit-branch slot where yours holds call setup needs `return;` after the final call.
- A loop entered by `b` to a bottom test, where yours tests at the top, is `i = 0; goto test; loop: ...; test: if (i < n) goto loop;`.
- Two loop variables take registers in declaration order, and their inits in statement order.
- `for` header increments run in written order: `for (i = 0; i < 16; i++, bit += bit)`.
- Store order and local declaration order set instruction order; separate early returns or a duplicated tail replace a shared exit.

## Globals and Addresses

- A global reached by `lui`/`addiu` needs a complete type over 8 bytes; smaller ones go `$gp`-relative.
- An access into a global is its offset from the symbol (`gGfx + 0x154F00`), never the low half shown.
- A `STB_LOCAL` function is `static` in its file; MWCC then keeps argument registers live across calls to it.
- A string of 7 bytes or less lands in `.sdata`; `// FLAGS: -str readonly` on line 1 gives `lui`/`addiu`.
- A `.rodata` `@N` is a local's brace initializer; never declare it `extern`.
- `addiu v1,base,K; addu v1,v1,i` (base first) is integer pointer arithmetic: `*(char *)((unsigned int)p + K + i)`.
- `(T *)((char *)this + N)` is computed once into a saved register; `char m_unkN[size]` cast with `(T *)m_unkN` is recomputed before each use.

## Classes

- Member constructors run in declaration order.
- `this` spilled at entry and reloaded before each access: take `Cls *volatile pThis` as the parameter.
- `this` spilled to `0x1C(sp)` is a member whose type declares a destructor; a subobject destructor call with `a1 = -1` destroys it, base classes get 0.
- A real destructor body gets its null test, delete flag and `__dl__FPv` from the compiler.
- `__nw__FUi`, a null test and a constructor call are one `p = new X;`; a shell class with the right size suffices.
- Vtable stores name the bare symbol (`__vt__6Class`), never the `%lo` offset added.

## Inline Helpers and Assembly

- A repeated expression is an inlined accessor: give each copy its own `{ }` block with fresh locals.
- A value landing in the wrong register under every spelling is copied first: `signed char n = nVal;`, as an inline parameter does.
- `asm { }` takes C locals as operands. Keep the block to the uncompilable run plus the store that consumes its register, and note the C form's score in a comment above it.
- Under `mwcps2-3.0-011126` bracket each `asm` block with `.set noreorder` / `.set reorder`.

## Compiler Versions

- `mwcps2-3.0-011126` pads short loops (`slti; nop; bnez; nop`) and builds `(char *)&g + N` at run time.
- `mwcps2-3.0.1-020123` emits extra short-loop and `c.lt.s`/`bc1f` nops that the default build drops.
- A file's `// COMPILER:` covers every function in it; check each function's match before you switch.
- A per-pass `sll i,2` where yours keeps a byte offset needs `#pragma opt_strength_reduction off`.
