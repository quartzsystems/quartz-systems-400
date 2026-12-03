# The calling convention of generated code

How `codegen` turns IR procedures into x86_64 functions and how those
functions call each other, the runtime and system APIs. The `codegen`
crate implements this document; `mi` builds the records it describes.

## 1. Target and backend

Cranelift `0.136.0`, pinned exactly, with the `x86` backend only:
System V calling convention, no position-independent code, no stack
probes, no libcalls. The ISA is `x86_64-unknown-linux-musl`. Generated
code also runs on another x86_64 host that can call `sysv64` functions,
which is how the tests run it.

Storage keeps IBM's byte layouts (`QIR.md` §2), so every multi-byte
integer is big-endian in memory. The x86 backend has no big-endian
memory operations; generated code byte-swaps around every integer load
and store, and moves floats through their integer bit patterns. Fat
pointers are 16 bytes (`ILE.md` has the layout) and travel as `i128`
values; Cranelift's `enable_llvm_abi_extensions` is on so an `i128`
parameter or return value uses a register pair, as Rust's `u128` does.
One difference: an `i128` that finds a single argument register left
goes on the stack in both, but Cranelift leaves that register unused
while Rust gives it to the next integer argument. A Rust procedure
called from generated code whose second pointer would start in `r9`
with an integer after it takes an `i64` pad there (`sysapi::crt`).

## 2. The environment record

Every procedure receives a pointer to an `Env` as its first parameter:

| Offset | Field | Meaning |
|---|---|---|
| 0 | `statics` | base of the program's static area in the current activation group |
| 8 | `job` | the job record |
| 16 | `entry` | the current call-stack entry, runtime-owned |

The job record begins with three words generated code touches:

| offset | field | meaning |
|---|---|---|
| 0 | `pending` | `u64`, nonzero while an exception percolates |
| 8 | `cur_region` | `u32`, the `monitor` region the running code is in, 0 outside every region |
| 12 | `cur_stmt` | `u32`, the statement the running code is at |
| 16 | `depth` | `u32`, the call-stack depth: entries entered and not yet left (code generator version 2) |

Generated code stores `cur_region` before every call and every
runtime call that can raise, and `cur_stmt` at every `debug.stmt`.
`enter` and `leave` keep `depth`; a prologue reads it once, before
`enter`, to name the owner of the argument pointers it makes (§3.1).
The runtime's `enter` copies both into the caller's call-stack entry
and `leave` restores them, so each suspended entry's region and
statement are known at raise time (§7) and for the call stack display.

One `Env` exists per job. The runtime's `enter` sets `statics` to the
static area of the running program's activation in the current
activation group and `leave` restores the caller's, so a call across
programs needs no stub (`ILE.md` §4). A module's static frame lies
inside the program's static area at an offset fixed at bind time; that
offset reaches the code through a relocation (§5), so the same code
serves every activation group.

The job pointer in the `Env` aliases the runtime's own `&mut Job`. The
runtime makes the job escape (`act::escape`) before and after every
call into generated code, so the optimizer cannot keep job fields in
registers across a call that stores to them through the `Env`.

## 3. Procedure signatures

```
proc(env: i64, argc: i64, opdesc: i64, [retbuf: i64,] params...) -> [value]
```

- `env`: the environment record.
- `argc`: the number of arguments the caller passed, `*OMIT` ones
  included; `%PARMS` reads it. Trailing `*NOPASS` parameters that were
  not passed are present as null pointers or zero values.
- A program entry procedure takes `argv` instead of its parameters:
  the address of an array of `argc` parameter addresses, which is what
  a dynamic call (`call_pgm`) and a bound call to the entry both build.
  The prologue reads each parameter's address from it, null when not
  passed.
- `opdesc`: the operational descriptor list, or 0 when the caller
  passed none. A caller builds one for a callee declared `opdesc`
  (a `proc`, `extern proc` or `proto` with the keyword): a native
  `i32` entry count (one per declared parameter, or per argument when
  more are passed) and 4 reserved bytes (`OPDESC_HEADER`, 8), then
  24 bytes per argument (`OPDESC_ENTRY`): native `i32`s `desc_type`
  (0 not passed or `*OMIT`, 2 element, 3 array), `datatype` (0
  untyped, 1 numeric, 2 char, 3 varchar, 4 UCS-2, 5 varying UCS-2, 6
  graphic, 7 date, time or timestamp), `info1` (an array's element
  count), `info2` (reserved), `length` (the bytes of the argument, or
  of one array element; a `*VARSIZE` literal's own length) and 4
  reserved bytes. `enter` keeps the list in the call-stack entry and
  `CEEDOD` answers from it (`codegen::abi::describe` and
  `mi::opdesc`). The codes are a QS/400 reading of `CEEDOD`'s.
- `retbuf`: present when the return type is not a register type; the
  caller provides storage of the type's size and the callee writes it.
- Parameters in declaration order: a by-reference parameter is a
  16-byte pointer to the caller's storage, an `i128` like a pointer
  passed by value (§3.1; an `*OMIT` argument is the null pointer); a
  by-value parameter of a register type is the value itself; a by-value
  parameter of a storage type is the native address of the caller's
  storage, and the callee copies it into its own frame on entry.
- The return value, for a register return type, in the convention's
  return register.

Register types map to Cranelift types: `i8 u8 ind` are `i8` (`ind` is
0 or 1 in a register, `'0'`/`'1'` in storage), `i16 u16` `i16`, `i32
u32` `i32`, `i64 u64` `i64`, `f32`, `f64`, `ptr procptr` `i128`.

Code generator version 1 (V1R1M0, V1R2M0) passed a by-reference
argument as an 8-byte native address. Version 2 passes a pointer, as
IBM i does, for two reasons: a parameter passed by reference and a
pointer passed by value are then the same argument, so a call through
a procedure pointer whose prototype says one while the procedure
declares the other works (HTTPAPI's `recvdoc` calls `rcvToBuf` that
way); and the callee learns which entry owns the storage behind a
parameter, so `%ADDR` of the parameter addresses the caller's space and
lives as long as the caller does (HTTPAPI's `getBufferInfo`).

### 3.1 Argument pointers

A pointer a caller makes for its own storage would cost a runtime call
per argument if it named a space (§4). It is an *argument pointer*
instead, built inline from the storage's native address:

| Bytes | Field | Meaning |
|---|---|---|
| 0 | kind | 4 (`PtrKind::Arg`) |
| 1 | flags | bit 0: the owner's automatic storage (its frame space, §4) |
| 2-3 | owner | the call-stack depth of the entry that owns the storage, `u16`; `0xFFFF` deeper than that |
| 4-7 | end | the low 32 bits of the address one past the argument's last byte |
| 8-15 | address | the native address |

The caller is the owner of its automatics, by-value parameters,
literal and register temporaries (flag set) and of its large
automatics, statics and imported data (flag clear; the runtime knows a
static by its address). A program entry procedure's parameters come as
native addresses (`argv`); its prologue makes them argument pointers
owned by the entry's caller, each covering 16 MiB (a space's largest
size), as the caller's storage may be longer than the parameter
declares. Everything else is passed as the pointer
it already is, moved on by the place's offset (added to bytes 8-15,
which serves both forms): a based variable or a `[%p]` place passes its
basing pointer (a space pointer the callee validates), and a
by-reference parameter passed on passes the pointer it came in as, so
the owner stays the entry that owns the storage. A based variable or a
deref place with an offset or an index raises `MCH3601` in the caller
when its pointer is null; a whole one passes the null pointer.

The callee's prologue, before `enter`, takes each by-reference
parameter's native address from its pointer: an argument pointer's
bytes 8-15, null's 0, and any other kind through `deref` (a dead space
raises `MCH3402` against the caller, as a caller's own `deref` did in
version 1, and the procedure returns without entering). A pointer
parameter passed by value that arrives as an argument pointer (the
caller's prototype passed by reference) is made a space pointer there
through `ptr_arg`, so no argument pointer is ever stored: they exist in
registers and on the native stack only for the length of a call.

`addr` of a place inside a by-reference parameter, a based variable or
a deref place calls `ptr_arg` with the pointer moved on by the place's
offset and the place's length: an argument pointer becomes a space
pointer over that length or to the pointer's end, whichever is
further, owned by the depth it names (the owner's frame space when its
flag is set), so it dies when that entry returns and not before; a
space pointer is returned as it is. Owner 0 (a Rust caller at command
level) counts as 1, and `0xFFFF` as the depth `ptr_arg` runs at,
which is never shallower than the owner. The runtime's other pointer
functions accept an argument pointer as the bytes from its address to
its end, refusing one whose owner is deeper than the running entry
(`MCH3402`).

### 3.2 Native procedures

Bound procedures the runtime provides (`*SYSTEM` imports: `QLEAWI`,
`QC2LE`, the RPG runtime's `_QRNX_*`, `QGLDCLNT`, `QSQCLI` and the
rest) keep version 1's convention: a by-reference parameter is a native
address. When the loader resolves a `*SYSTEM` import whose prototype in
the importing module has a by-reference parameter, it places an
*adaptor* there instead (`codegen::adaptor`, made once per procedure
and prototype shape and kept for the process): it takes each
by-reference pointer's native address as a prologue does (a `deref`
that raises returns zeros, the caller's poll seeing the condition) and
calls the procedure with the version 1 arguments. A prototype without
one resolves to the procedure itself. A procedure pointer taken to a
`*SYSTEM` import is the adaptor's address.

Rust code that calls generated procedures (condition and cancel
handlers, `XML-SAX`, `XML-INTO` and `DATA-INTO` handlers, user exit
procedures, external procedures called dynamically) passes argument
pointers it makes with `FatPtr::arg` over its native addresses, owned
by the depth that called the runtime and covering 16 MiB, as a
program's parameters do.

### 3.3 Objects made by version 1

A `*MODULE`, `*PGM` or `*SRVPGM` keeps the IR its code came from and
the version of the code generator that made the code (`ModuleCode::
version`, the module header's `codegen_version`). The payload formats
are unchanged by version 2 (no `fmtcheck` version moves); what changed
is the code inside. The loader translates a module made by another
version again from its IR when it activates the program (`act::load`,
counted in `Activator::retranslated`), and `QFRCCVNRST` and the release
upgrade (`ile::store::retranslate`) write the new code back, so version
1 and version 2 code never call each other.

## 4. Frames and storage

Automatic variables and by-value parameters are stack slots in the
procedure's native frame, initialized on entry from the variable's
`inz` bytes or the type's defaults. Static variables, including a
procedure's own `static` and `const` ones, lie in the module's static
frame, laid out in declaration order with pointer-holding types aligned
to 16; `StaticLayout` gives every slot and the frame's initial bytes.
A literal passed by reference is placed in a temporary slot of the
parameter's type.

A `based` variable or a `[%p]` deref goes through the runtime's `deref`
(§6), which validates the fat pointer and returns a native address.
An automatic or by-value parameter over 32 KiB, and the largest until
the rest of the entry's fit in 256 KiB, does not take a stack slot: after
`enter` the prologue asks `auto_alloc` for it (a fill byte when its
initial bytes are all one, else the bytes are stored), and `leave`
releases what the entry was given; the native stack of a job thread is
not large enough for RPG's 16 MB fields. Its address is a space of its
own, owned by the entry.

`addr` of an `auto` variable or a by-value parameter passes `frame` 1 to
`ptr_addr`: the entry's automatic storage is one space per call-stack
depth, grown over every automatic address the entry takes, so a pointer
advanced past one automatic variable reads its neighbour (as on the
machine, where the stack is one space) and dies when the entry returns.
A static area, a heap block and a mapped user space keep exact bounds.
`addr` of a place in a by-reference parameter, a based variable or a
deref place goes through `ptr_arg` instead (§3.1): its storage is the
owner's, not the entry's.
Array indexes are bounds-checked against the declared element count;
an index out of range raises `MCH0603`.

## 5. Relocations

Each procedure is compiled on its own and the module's procedures are
concatenated, 16-byte aligned. Calls between procedures of one module
are PC-relative and resolved at code generation. What remains for the
loader, in `ModuleCode::relocs`:

| Target | Kind | Value written |
|---|---|---|
| `Runtime(fn)` | `Abs8` | the address of runtime table entry `fn` |
| `ImportProc(name)` | `Abs8` | the address of the exported procedure |
| `StaticFrame` | `Abs8` | this module's frame offset in the program's static area |
| `ImportData(name)` | `Abs8` | the frame offset of the exporting module plus the variable's offset |
| `AttnFlag` | `Abs8` | the address of the runtime's attention flag (`mi::rtlib::ATTN`) |

`Abs8` sites are the 8-byte immediate of a `movabs`; the loader writes
the value plus the addend. `Loaded::new` does this for a `ModuleCode`
against a resolver and makes the mapping executable.

## 6. The runtime call table

Generated code never looks a symbol up. Each runtime function has a
fixed index (`RtFn`), the relocation names the index, and the runtime
(`mi::rtlib::table`) fills a table of addresses in the same order. All
take `env` first (except `copy`) and use the System V convention. A
storage operand is a pair of `i64` words: the native address and a
type descriptor (`TypeDesc`: kind, length or digits, scale, precision or
a varying type's 4-byte prefix (0 for 2), date or time format, and bit 56, set in `RPGLE` modules,
for RPG's data rules: the positive sign `F` in packed and zoned data,
a double taken as its exact decimal value, and a decimal operand of a
float operation rounded toward zero). An absent optional operand is 0, an
absent optional length is -1.

| Index | Function | Operands after `env` | Returns |
|---|---|---|---|
| 0 | `raise` | `cond: i32` | |
| 1 | `enter` | `code, argc, opdesc` | |
| 2 | `leave` | | |
| 3 | `deref` | `lo, hi` | native address |
| 4 | `copy` | `dst, src, len` (no `env`) | |
| 5 | `mov_str` | `dst, dty, src, sty` | |
| 6 | `dec_bin` | `op, dst, dty, a, aty, b, bty, prec, flags` | |
| 7 | `dec_un` | `op, dst, dty, src, sty, halfadj` | |
| 8 | `dec_cmp` | `a, aty, b, bty` | `i32` -1, 0, 1 |
| 9 | `dec_to_int` | `src, sty, bits, signed, chk` | `i64` |
| 10 | `dec_to_float` | `src, sty` | `f64` |
| 11 | `convert` | `dst, dty, src, sty, opts` | |
| 12 | `str_cat` | `dst, dty, a, aty, b, bty` | |
| 13 | `str_subst` | `dst, dty, src, sty, start, len` | |
| 14 | `str_scan` | `needle, nty, hay, hty, start` | `i32` |
| 15 | `str_check` | `set, sty, src, srcty, start, reverse` | `i32` |
| 16 | `str_xlate` | `dst, dty, from, fty, to, tty, src, sty, start` | |
| 17 | `str_trim` | `dst, dty, src, sty, chars, cty, side` | |
| 18 | `str_cmp` | `a, aty, b, bty` | `i32` -1, 0, 1 |
| 19 | `str_len` | `src, sty` | `i32` |
| 20 | `str_setlen` | `dst, dty, n` | |
| 21 | `str_replace` | `dst, dty, src, sty, repl, rty, start, len` | |
| 22 | `dt_add` | `dst, dty, src, sty, n, unit` | |
| 23 | `dt_diff` | `a, aty, b, bty, unit` | `i64` |
| 24 | `dt_extract` | `src, sty, unit` | `i32` |
| 25 | `dt_test` | `src, sty, datfmt, timfmt` | `i32` 0 or 1 |
| 26 | `dt_now` | `dst, dty` | |
| 27 | `ptr_addr` | `out, native, len, frame` | 16 bytes at `out` |
| 28 | `ptr_add` | `out, ptr, n` | 16 bytes at `out` |
| 29 | `ptr_diff` | `p, q` | `i64` |
| 30 | `proc_addr` | `out, code` | 16 bytes at `out` |
| 31 | `dsply` | `src, sty, reply, rty` | |
| 32 | `monitor_match` | `kind, a, b` | `i32` 0 or 1 |
| 33 | `call_pgm` | `name, lib, argc, argv` | |
| 34 | `call_pgm_var` | `addr, len, argc, argv` | |
| 35 | `call_pgm_ptr` | `ptr, argc, argv` | |
| 36 | `proc_target` | `ptr` | code address, 0 when invalid |
| 37 | `alloc` | `out, n` | 16 bytes at `out` |
| 38 | `realloc` | `out, ptr, n` | 16 bytes at `out` |
| 39 | `dealloc` | `ptr` | |
| 40 | `sndpgmmsg` | `msgid, msgf, lib, data, dty, type, to_kind, to_n, key` | |
| 41 | `rcvmsg` | `pgmq_kind, pgmq_n, type, key, rmv, msg, mty, msgid, data, dty, keyout, sev, sevty` | `i32` 0 or 1 |
| 42 | `rmvmsg` | `pgmq_kind, pgmq_n, key, clear` | |
| 43 | `db_open` | `file, infds, infds_desc` | `i32` status |
| 44 | `db_close` | `file` | `i32` status |
| 45 | `db_io` | `file, op, rec, rec_desc, key, key_desc, rrn, fmt, nolock, nulls, nulls_desc` | `i32` status; `nulls` the record's null map, a byte per field (`F1` null), filled by a read and stored by a write or update |
| 46 | `dev_io` | `file, op, fmt, rec, rec_desc` | `i32` status |
| 47 | `dtaara` | `op, name, lib, data, data_desc` | |
| 48 | `dtaq_snd` | `name, lib, data, len` | |
| 49 | `dtaq_rcv` | `name, lib, data, cap, wait` | `i32` length |
| 50 | `rslvsp` | `out, type, name, lib` | 16 bytes at `out` |
| 51 | `dbg_stmt` | `n` | debug variant only |
| 52 | `dbg_var` | `name, addr, desc` | debug variant only |
| 53 | `attn` | | the attention flag was set |
| 54 | `prt_ctl` | `file, fmt, rec, rec_desc, ctl` | `i32` status: a printer line under `ctl`, space before, space after, skip before and skip after packed 16 bits each from the top |
| 55 | `dsp_io` | `file, op, fmt, rec, rec_desc, rrn, inds, inds_desc` | `i32` status |
| 56 | `auto_alloc` | `size, fill` | `i64` address of `size` bytes of `fill`, owned by the running entry |
| 57 | `file_ref` | `file` | `i32` handle on the open file |
| 58 | `file_bind` | `file, handle` | |
| 59 | `ptr_arg` | `out, lo, hi, len` | 16 bytes at `out`: the pointer `lo, hi` as a space pointer, an argument pointer resolved over `len` bytes (-1: to its end) (§3.1) |

`fileref` gives a handle (an index into the job's table of passed
files) on the file as the running activation has it; `filebind` makes
the declared file the handle's until the entry leaves (a stack of
bindings by call depth, so a recursive or nested call binds its own),
which is how a file reaches a procedure as a parameter (RPG's
`LIKEFILE`).

`file` is the index of the module's file declaration; the runtime
finds the declaration through the running entry's program and keeps
the open file per activation (static area), module and index, so each
activation of a program has its own files, closed when its group is
reclaimed. Operation codes: `db_io` 1 `READ`, 2 `READP`, 3 `READE`, 4
`READPE`, 5 `CHAIN`, 6 `SETLL`, 7 `SETGT`, 8 `WRITE`, 9 `UPDATE`, 10
`DELETE`, 11 `UNLOCK`, 12 `FEOD`; `dev_io` 1 `WRITE`, 2 `READ`, 3
`EXFMT`; `dtaara` 1 lock, 2 read, 3 write, 4 unlock. A key operand is
the key fields' bytes in record layout, a prefix allowed; a relative
record number is passed when there is no key.

Generated code polls the attention flag at every `debug.stmt` and
before every branch back to an earlier block (a loop's back-edge): a
load through the `AttnFlag` relocation and a branch to a cold block
that calls `attn`, which clears the flag and runs the job's attention
hook. The job process raises the flag on a timer so a running program
takes its break messages between statements; the in-memory runtime
never raises it.

`enter` is called in every prologue with the procedure's own code
address, its argument count and its descriptor list, so the runtime
can push a call-stack entry (with `%PARMS` for `CEETSTA` and the
descriptors for `CEEDOD`) and identify the procedure from the
program's procedure table; `leave` is called before
every return, and the spaces of automatic storage the entry handed out
die with it. `cond` is the number of the `MCHnnnn` message: `0601`,
`0602`, `0603`, `1202`, `1210`, `1211`, `1602`, `3401`, `3402`, `3601`,
`3602`, `4429`, or `100` for the RPG runtime's `RNX0100`. `prec` packs digits in its low byte and decimal positions in
the next; `flags` bit 0 is half-adjust; `opts` of `convert` packs
half-adjust, the date and time format index plus one, and a CCSID
(`codegen::rt::cvt_opts`). Literal operands are placed in temporaries
typed by the literal (`packed(d,s)` for numbers, `char(n)` for text);
a register operand is spilled to a temporary of its type.

*Phase 4, pending*: I/O, message, data area and data queue entries,
which widen the table in later checkpoints without renumbering.

## 7. Exceptions

An exception travels by return, not by unwinding. When generated code
detects a condition it calls `raise`; after `raise`, and after every
call to a procedure or a runtime function, it polls `job.pending` and,
when the flag is set, branches to its unwind block: `leave`, then
return zeros. The caller polls after the call and does the same, so the
pending exception percolates up the native stack one frame at a time
until a frame handles it. `raise` returning with the flag clear means a
handler resumed execution at the instruction after the failing one,
which is what IBM's reply `G` does; the failing operation's result is
then zero.

Inside a `monitor` region the poll branches to the region's dispatch
block instead of the unwind block. The dispatch block calls
`monitor_match` once per handler, in order, with the handler's
selector (`*ALL`, `*PROGRAM`, `*FILE`, a status range, or a message
identifier or prefix packed into a word); a match clears the pending
flag on the job and jumps to the handler's block; no match falls
through to the enclosing region's dispatch block, and the outermost
falls through to the unwind block, so an unhandled exception leaves
the procedure and percolates. Regions nest lexically, so the dispatch
chain follows the static nesting the verifier checked.

The handler search happens before any of that, inside `raise` (or
`sndpgmmsg`), while every frame is intact. `ModuleCode::regions`
lists each `monitor` region's handler selectors and its enclosing
region, numbered from 1 in lowering order; the region a suspended
entry is in comes from `cur_region` (§2). The runtime walks the
entries from the one the exception was sent to down to its control
boundary, asking each entry's condition handlers (`CEEHDLR`) newest
first, then its regions innermost first. A handler that resumes
clears the flag and `raise` returns; a region that matches leaves the
flag set and the dispatch chain above takes the exception once
percolation reaches that entry. Nothing up to the boundary brings the
function check and the inquiry (`ILE.md` §5). Cancel handlers
(`CEERTX`) run inside `leave` when an entry ends with the flag set.
This design needs no unwind tables; the statement map (§8) and
`cur_stmt` serve the call stack display and dumps.

Integer division by zero, overflow under `.chk`, `MIN / -1`, a narrowing
`cvt.chk` that loses a value, an out-of-range index and a null
by-reference parameter are checked explicitly and raised; nothing in
generated code relies on a hardware trap. `unreachable` is a trap.

## 8. Maps

`ProcCode::stmts` lists the native byte ranges of every `debug.stmt`
in code order; `ModuleCode::stmt_at` answers "which statement is this
offset in" for the call stack display and the debugger.

## 9. Limits of this checkpoint

Lowered: scalar arithmetic, comparisons, conversions between register
types and from numeric storage, control flow, `callb` to local and
imported procedures, `mov` between same-size storage and between text
types, loads and stores of every register type, `parms`, `passed`,
`omitted`, `debug.stmt`, every `dec.*`, `cvt`, `str.*` and `dt.*`
instruction, `addr`, `ptradd`, `ptrdiff`, `procaddr`, based and
deref places, `monitor`/`endmon`, `dsply`, `sndpgmmsg`, `rcvmsg`,
`rmvmsg`, `alloc`/`realloc`/`dealloc`, `dbopen`/`dbio`/`dbclose`,
`dspio`/`prtio`, `dtaara.*`, `dtaq.*`, `rslvsp`. Dynamic program calls,
`sysapi` (a program call into `QSYS`), calls through procedure and
system pointers and every I/O go through the runtime. `rem` of floats
is `a - b * trunc(a / b)`; a bare signature called by name is an
import of that name. Nothing the verifier accepts is
`CodegenError::Unsupported`.
