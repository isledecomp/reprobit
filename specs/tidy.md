# Tidy

A decompilation written before its classes were known calls members through mangled
`extern "C"` declarations such as `extern "C" void Add__6PArrayFPv(void*, void*);`. `rbit tidy`
lists those declarations with the class and method each stands for, and with `--accept` rewrites
their calls into the C++ they stand for. An edit stays only when a rebuild leaves every
function's verdict as it was.

## TIDY-1 Listing

`rbit tidy [dir]` scans the project's C-family files (`c`, `cc`, `cpp`, `cxx`, `c++`, `h`, `hh`, `hpp`, `hxx`, `inc`, `inl`) for `extern "C"` declarations of CodeWarrior-mangled names and prints one entry per symbol, by its first declaration, in name order. With `--json` the output has `externs`, each with `symbol`, `file`, `line`, `demangled`, `class`, `method`, `params`, `const`, `static`, `kind`, `skip`, `class_declared`, `class_defined`, `class_file`, `owners`, `calls` and `other_uses`. `kind` is `constructor`, `destructor`, `method`, `static-method`, `static-data`, `new-array`, `new` or `other`. `owners` lists each step whose reference object defines the symbol (`via` `reference-object`) or whose symbol map names it (`via` `reference-symbols`). `calls` lists each call with `file`, `line` and its text.

Given a source declaring `Add__6PArrayFPv` and calling it once, a class `PArray` with a body, and a reference object defining `Add__6PArrayFPv`
When `rbit --json tidy` runs
Then the entry has `demangled` `PArray::Add(void*)`, `kind` `method`, `class_defined` true, one owner via `reference-object`, one call and no other uses

## TIDY-2 Constructors And New

With `--accept`, `Class* p = (Class*)__ct__<Class>Fv(__nw__FUi(n));` becomes `Class* p = new Class();`; the `__nw__` declaration goes with it once nothing else uses it.

Given a call of `__ct__7PhysicsFv` whose argument is a `__nw__FUi` call
When `rbit tidy --accept` runs and the rebuild keeps every verdict
Then the call reads `new Physics()`, the class declares `Physics();`, and the `__ct__` and `__nw__` declarations are removed

## TIDY-3 Destructors

With `--accept`, `if (p) __dt__<Class>Fv(p, 1);` becomes `if (p) { delete p; }`, and `delete (Class*)(x);` when `x` is not a pointer declared as `Class *x`. A method call becomes `((Class*)(first))->Method(rest)`, a static method call `Class::Method(args)`, and a use of static data `Class::member`. A method the class declares `virtual` is called as `Class::Method` so the call stays direct. Each rewrite adds the member to its class when the class does not declare it.

Given `if (p) __dt__6PArrayFv(p, 1);` with `PArray *p` declared and a call `Add__6PArrayFPv(p, q)`
When `rbit tidy --accept` runs and every verdict stays
Then the text reads `if (p) { delete p; }` and `((PArray*)(p))->Add(q);`, and `PArray` declares `~PArray();`

## TIDY-4 The Verdict Gate

Each rewrite is written, the project is rebuilt with the step cache, and every function is graded; the edit is kept only when each function's grade and match share equal the original's. Otherwise the files are put back and the edit is reported `reverted`, with the `unit: function` pairs that changed, or the build error. A project that does not build as it is stops the command. The exit status is 0 when edits are reverted, because the report names them.

Given a rewrite after which the rebuilt `_f` no longer matches its reference
When `rbit tidy --accept` runs
Then the file keeps the original call, the edit is `reverted` with `changed` `["compile.main: _f"]`, and the command exits 0

Given another rewrite that changes no verdict
When the same run reaches it
Then it is `kept` and stays in the file

## TIDY-5 Forms Left Alone

`rbit tidy --accept` leaves these and reports each use as `skipped` with a reason; it never guesses at them:

- operators, nested classes (`Q2…`) and template classes;
- a constructor on existing storage (placement `new`, a stack object), since only a `__nw__` argument says the object is heap allocated;
- a destructor whose flag is not the literal `1`, or whose call is used as an expression;
- an array allocation `__nwa__FUi` whose element type no `(T*)` cast gives, or is a class, since its `sizeof` is not in the text;
- `__dl__` and `__dla__` delete forms;
- `extern "C" { … }` blocks;
- a use that is not a call, such as an address taken;
- a class with no body in the project, or only a forward declaration;
- a method the class does not declare, in a class with a base, when some class in the project declares that name `virtual`, since the new declaration could override it.

Given a call of `__dl__FPv`
When `rbit tidy --accept` runs
Then the call is unchanged and its edit is `skipped` with a reason naming the delete form

## TIDY-6 Reading Changes Nothing

Without `--accept`, `rbit tidy` writes no file and the JSON has no `edits`. With `--accept` it also has `edits`, each with `file`, `line`, `symbol`, `before`, `after`, `status` (`kept`, `reverted` or `skipped`), `reason` and `changed`, and the counts `kept`, `reverted` and `skipped`.

Given a project with mangled externs
When `rbit tidy` runs without `--accept`
Then every source is byte for byte as before and the JSON has no `edits`

## TIDY-7 Type Sizes Come From the Project

The engine knows no platform's type sizes. `rbit tidy --accept` rewrites an array allocation `(T*)__nwa__FUi(n * size)` into `new T[n]` only when the project's `[tidy.sizes]` table gives `size`: one entry per scalar type, spelled with its words in order and without `const`, `volatile`, `signed` or `unsigned` (`char`, `bool`, `short`, `int`, `long`, `float`, `double`, `long long`), and `pointer` for any `T*`. A type the table lacks, or a project with no table, leaves that use `skipped` with a reason that names `[tidy.sizes]` and the type; the constructor, destructor and method rewrites need no size and go on.

Given `short* b = (short*)__nwa__FUi(2 * n);` and a project whose `[tidy.sizes]` sets `short = 2`
When `rbit tidy --accept` runs and every verdict stays
Then the text reads `short* b = new short[n];` and the edit is `kept`

Given the same source and a project without `[tidy.sizes]`
When `rbit tidy --accept` runs
Then the call is unchanged and its edit is `skipped` with a reason naming `[tidy.sizes]` and `short`
