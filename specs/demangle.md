# Demangle

Decompilation projects name functions by their linker symbols, and a mangled symbol spells out
its class, method and parameter types. `rbit demangle` reads those parts back, so an agent can
tell `Raven::Execute` from a constructor without guessing at the text. It tries the schemes in
a fixed order: CodeWarrior, then MSVC, then Itanium.

## DEMANGLE-1 CodeWarrior Fields

`rbit demangle` reads a CodeWarrior/cfront symbol into its full name, class, method and parameter types, and sets `const` where the mangling says so.

Given the CodeWarrior symbol `what__Q23std9exceptionCFv`
When `rbit demangle what__Q23std9exceptionCFv` runs
Then `scheme` is `codewarrior`, `class` is `std::exception`, `method` is `what`, `params` is empty and `const` is true

Given the symbol `CreateHitMarkFx__15EntityBaseClassFPA4_fQ215EntityBaseClass14eHitObjectTypeQ215EntityBaseClass14eHitWeaponTypeb`
When `rbit demangle` runs on it
Then `params` is `float(*)[4]`, `EntityBaseClass::eHitObjectType`, `EntityBaseClass::eHitWeaponType`, `bool` in that order

Given the symbols `__pl__5PVec3FR5PVec3`, `__nw__FUi` and `__vt__6Player`
When `rbit demangle` runs on all three
Then they demangle to `PVec3::operator+(PVec3&)`, `operator new(unsigned int)` and a name with class `Player`, and `virtual` is null for each, because CodeWarrior does not mark it

## DEMANGLE-2 MSVC With Virtual

`rbit demangle` reads an MSVC symbol into the same fields, and sets `virtual`, `static` and `const` from the member function's own encoding.

Given the MSVC symbol `?F@Base@@UAEXXZ`, a public virtual member
When `rbit demangle ?F@Base@@UAEXXZ` runs
Then `scheme` is `msvc`, `class` is `Base`, `method` is `F`, `params` is empty and `virtual` is true

Given the MSVC symbols `?g@Base@@QBEHXZ` and `?s@Base@@SAHH@Z`
When `rbit demangle` runs on both
Then the first has `const` true and `virtual` false, and the second has `static` true and the parameter `int`

## DEMANGLE-3 Itanium

`rbit demangle` reads an Itanium `_Z` symbol into its full name, class, method and parameter types, and sets `const` from the trailing qualifier.

Given the Itanium symbol `_ZNK3foo3barEi`
When `rbit demangle _ZNK3foo3barEi` runs
Then `scheme` is `itanium`, `class` is `foo`, `method` is `bar`, `params` is `int` and `const` is true

Given the Itanium symbol `_ZN3foo3barEiPKc`
When `rbit demangle` runs on it
Then `params` is `int`, `char const*` and `virtual` and `static` are null, because the parts this reads do not encode them

## DEMANGLE-4 Unmangled Input

`rbit demangle` reports a name no scheme reads as not mangled, and exits 0.

Given the plain C name `main`
When `rbit demangle main` runs
Then it exits 0 with `mangled` false and `scheme`, `demangled`, `class`, `method` and `params` null

Given one mangled and one plain symbol
When `rbit demangle` runs on both
Then each is reported in the order given

## DEMANGLE-5 JSON Shape

With `--json`, `rbit demangle` prints one array with an object per symbol, in the order given, and every object carries every key.

Given `rbit --json demangle` with one symbol
When it runs
Then the output is an array of one object with the keys `symbol`, `mangled`, `scheme`, `demangled`, `class`, `method`, `params`, `const`, `static` and `virtual`

Given a symbol whose flags the scheme does not encode
When it runs
Then each of those flags is null rather than false
