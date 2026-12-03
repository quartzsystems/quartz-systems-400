# Database: open questions

Semantics the Phase 3 code implements by best guess. Each entry names
the behaviour QS/400 has today and the test that would settle it on a
real IBM i. When an answer arrives, fix the code, add the case to the
conformance kit and delete the entry.

## DDS compiler

**DATSEP/TIMSEP(*JOB) in a physical file.** Rejected (DDS0206). The DDS
reference describes `*JOB` for display and printer files; a database
field needs a fixed separator because it decides the stored bytes.
Test: `CRTPF` a field `L DATFMT(*MDY) DATSEP(*JOB)` and see whether the
compile fails and, if not, what `DSPFFD` reports as the separator.

**Binary fields of 10 to 18 digits.** Accepted and stored in 8 bytes
(`B 1-4` is 2 bytes, `5-9` is 4); the 2026-10-22 capture's `DSPFFD`
agrees (`FB18 B 18` has buffer length 8). What the record holds after
RPG writes `99999999999999999` still needs an RPG compiler.

**Floating point longer than 9 digits without FLTPCN.** Error DDS1032:
`*SINGLE` is the default and takes at most 9 digits. Test: `CRTPF` with
`F 15 2` and no `FLTPCN`; does the compile fail or silently choose
`*DOUBLE`?

**TEXT at the file level.** Accepted and kept as the file's text (the
PF has one format, so the record text would otherwise be the only
text). Test: a DDS source with `TEXT('x')` before the `R` line.

**REFFLD(... *SRC) when the field is defined twice earlier.** The
latest earlier definition wins. Test: two earlier fields of the same
name in different formats of an LF, then a `*SRC` reference.

**`+` continuation inside a quoted string.** The blanks before the `+`
are kept and the next line's leading blanks are dropped, so
`TEXT('A +` / `B')` is `A B`. Test: compile it and read the text with
`DSPFFD`.

**Validity keywords on a reference field.** Any of `CHECK`, `VALUES`,
`RANGE`, `COMP` on the referencing field drops all four from the
referenced one; `EDTCDE` or `EDTWRD` drops both. Test: reference a
field that has `RANGE` and add `CHECK(ME)`; `DSPFFD` shows what is kept.

**A dangling continuation sign.** The text so far is parsed anyway, so
`TEXT('x' +` followed by a new entry reports both DDS0103 and the
unbalanced keyword. IBM may report only the first.

## Logical files

**Select/omit on a field outside the format.** Rejected (DDS4009): the
`S`/`O` field must be a field of the logical file's format. Test: an LF
with a field subset and `S CUSTYP COMP(EQ 'A')` where `CUSTYP` is not
in the subset.

**A join format with no field lines.** Takes every field of the primary
file (file 1), as a `PFILE` format without field lines takes every
field of its file. Test: `CRTLF` a join LF with `R`, `J` and `K` lines
only, then `DSPFFD`.

**CONCAT typing.** Zoned when every part is zoned (digits added, no
decimals), else character over the parts' bytes; packed and binary
parts are allowed as bytes, dates, times, timestamps, floats and
graphic fields are not (DDS4016). Test: `CONCAT` of a packed and a
character field, `DSPFFD` for type and length.

**SST of a zoned field.** The result is character. Test: `SST(ZONED 1
2)` and `DSPFFD`.

**Key attributes across formats.** A keyed multi-format LF needs keys
(or `K *NONE`) in every format, but the key fields' types and lengths
are not required to match between formats. Test: two formats keyed on
`P 7` and `A 10`; does `CRTLF` fail?

## Decimal arithmetic

**`*RESDECPOS` semantics.** Implemented as a floor: when the 63-digit
limit forces decimal positions to be dropped from an intermediate
result, they are never dropped below the result field's decimals, and
the integer digits shrink instead (size error if the value then does
not fit). Test: `EVAL(R)` and plain `EVAL` of `A * B / C` with `A`, `B`
40,20 into a 15,5 result, compare values; the qdecimal fuzzer covers
this.

**Nonzero pad nibble in an even-digit packed field.** Treated as a
decimal data error (MCH1202). Test: write `X'1123C'` into a `P 2,0`
field with `CHGPF`-free means (CPYF *NOCHK from a character file) and
read it with RPG.

**Zones before the sign byte of a zoned field.** Must be `F`; blanks
are a decimal data error, as RPG reports without `FIXNBR(*ZONED)`.
Test: a zoned field holding `X'40404040C1'` read by RPG and by SQL.

**Binary field holding more than its digits.** Returned as held
(`B 4,0` with 32767 reads as 32767). RPG truncates to the declared
digits on read; `db` will decide which view record I/O exposes. Test:
write 32767 through SQL into a `B 4,0` column and read it back in RPG.

## Files and members

**Message for a full member.** `SIZE` reached is a typed error without a
message ID. Test: fill a `SIZE(5 0 0)` member on the machine and note
the CPF message the write fails with.

**Order of reused slots.** With `REUSEDLT(*YES)` the lowest free RRN is
reused first. Test: delete RRNs 4 and 2, write twice, `DSPPFM` the
RRNs.

**Varlen storage.** A `VARLEN` field is stored at its maximum length in
the slot; the `ALLOCATE` length and overflow are not implemented, so
`DSPFD` size figures differ from the machine's for such files.

## Access paths

**`ALTSEQ`.** Not applied to key bytes; the table name is kept. Test: a
keyed PF with `ALTSEQ` and mixed-case data, read in key order.

**Null key fields under `DESCEND`.** The null byte is complemented with
the rest of the part, so a null sorts low in a descending key. The
machine may still sort nulls high. Test: a `DESCEND` key over an
`ALWNULL` field with null and non-null records.

**Two-digit years in date keys.** `*MDY`, `*DMY`, `*YMD` and `*JUL`
keys read 40 to 99 as 1940 to 1999 and 00 to 39 as 2000 to 2039. Test:
a date key over `DATFMT(*MDY)` with 12/31/39 and 01/01/40, read in key
order.

**`CONCAT` of zoned fields.** Interior parts have their sign zones
forced to `F`; the last part keeps its sign; the result is zoned when
every part is zoned. Test: `CONCAT` of two `S` fields holding -1 and 2.

**Select/omit default.** Records no statement applies to are selected
when the last statement is an omit and omitted when it is a select.
Test: `S A COMP(EQ 'X')` alone, and `O A COMP(EQ 'X')` alone, with
records of both kinds.

**Join logical files.** The path and key come from the primary file.
A read joins each secondary by its `JFLD` pairs and returns one record
per matching secondary record, in `JDUPSEQ` order when given, else the
secondary's arrival order; without `JDFTVAL` an unmatched primary
record is omitted, with it the secondary's fields are zero and blank.
The secondary is searched through its own access path when the path
leads with the `JFLD` fields, else scanned. A select/omit statement on a
secondary field runs at read time. Test: `ORDJOIN` in the kit against a
customer with two orders; the order IBM gives duplicates without
`JDUPSEQ`, and whether `JDFTVAL` gives a date field blanks or
`0001-01-01`.

**Message for a keyed read of an invalid path.** `PathInvalid` carries
CPF5090 as a placeholder. Test: open a `MAINT(*REBLD)` LF for keyed
input after a write and note the message.

## Record-level access

**Lock release on a failed read.** Every read operation first releases
the record held for update, so a `CHAIN` that finds nothing or a `READ`
at end of file leaves no lock. Test: `CHAIN` with lock, then a `CHAIN`
to a missing key, then `UPDATE`: 01221 here.

**Position after a not-found `CHAIN` by key.** The file is positioned
before the first record with a key above the argument, so a `READ` gives
that record. Test: `CHAIN` to a key between two records, then `READ`.

**Position after an `UPDATE` that changes the key.** The next `READ`
continues after the record's old key, so a record whose key moved up may
be read again. Test: update a key field to a higher value, then `READ`.

**`READE` with a mismatch.** Settled by the pub400 capture (IBM i 7.5,
2026-10-22): `%EOF` comes on and the file stays at its end until it is
positioned again, so a following `READ` is end of file too (`00011`);
`READPE` likewise leaves the file at its start.

**`SETLL` with no record.** Settled: `%FOUND` is off and the status is
`00012`, as for `CHAIN`; `SETLL *HIVAL` finds nothing. `SETGT` with no
record after it is `00012` as well.

**The built-ins between operations.** Settled: `%FOUND`, `%EQUAL` and
`%EOF` keep their values until an operation sets them. CHAIN, SETLL and
SETGT set `%FOUND` and, when they find a record, turn `%EOF` off; SETLL
alone sets `%EQUAL`; the READ family sets `%EOF`; CLOSE turns `%EOF` on;
WRITE, UPDATE, DELETE without a key, UNLOCK and errors leave all three.
The `rla` driver (`sql::rla`) keeps them so per file.

**`UPDATE` after a read without a lock.** Settled: `01221`, as here.

**Writes through logical files.** `WRITE`, `UPDATE` and `DELETE` on an
open data path over a logical file go to the based-on member when every
field of the format is a based-on field (renamed or not) of one file; a
join format or a derived field (`CONCAT`, `SST`) refuses. A write gives
the based-on fields the format lacks their `DFT`, else zero or blank,
never null. Test: `WRITE` through an LF over a PF with an `ALWNULL`
field without `DFT`, then `DSPPFM` in hex: null or blank?

**Messages.** `NoLockedRecord` carries CPF501B and `DuplicateKey` CPF5026 (what an RPG
INFDS shows on pub400 for 01221 and 01021); `FileLocked` carries CPF4128.

**Shared open data path with other usage.** A `SHARE(*YES)` open that
needs input, output, update or delete the existing path was not opened
for fails with `ShareMismatch` (CPF4123 as a placeholder). The machine
may instead open the path with the union of usages when the first open
has not read yet. Test: `OVRDBF SHARE(*YES)`, `OPNDBF OPTION(*INP)`,
then call an RPG program that updates the file.

**Position of a shared path on a later open.** The second program sees
the path where the first left it, and its `POSITION` override is not
applied. Test: two programs sharing a file, the first reads two records,
the second reads one.

**`POSITION(*KEYB)` before the first record.** When no record is below
the key the first read returns the first record of the file. Test:
`OVRDBF POSITION(*KEYB 1 CUSREC 0)` on a file whose lowest key is 1,
then `READ`.

**`POSITION(*RRN n)` on a keyed logical file.** Refused; on a keyed
physical file the reads go on in key order from that record. Test:
`OVRDBF POSITION(*RRN 4)` over a keyed LF, read twice.

**`WAITRCD`.** The storage service answers a locked record with
`01218` at once; the job waits, trying every 50 ms in `LCKW`, for as
long as `WAITRCD` says (`*IMMED` not at all, `*NOMAX` until the lock is
free). The console's own database commands do not wait. Test:
`WAITRCD(5)` on a file, a record held by another job for ten seconds,
`CHAIN` for update: the machine's `01218` arrives after five seconds.

**`SEQONLY` and `NBRRCDS`.** Kept and ignored: records are never
blocked, so no read ever misses another job's write. Test: none.

## Utilities

**`RGZPFM KEYFILE` with a select/omit logical file.** Records the
logical file leaves out follow the selected ones in arrival sequence.
Test: `RGZPFM KEYFILE(lib/lf mbr)` over an LF with `S` statements; does
the command fail, or where do the omitted records land?

**`CPYF FMTOPT(*MAP)` with extra from-fields.** Refused: `*DROP` must
be given too. `*DROP` alone is refused when a to-field has no source.
Test: `CPYF FMTOPT(*MAP)` between files where each has a field the
other lacks.

**`CPYF MBROPT(*UPDADD)` on a non-unique to-member.** Behaves as `*ADD`;
with a `UNIQUE` path the record with the same key is updated in place.
Test: `*UPDADD` into a keyed file without `UNIQUE`.

**`CPYF` duplicate keys and `ERRLVL`.** A duplicate key, a mapping
error and a wrong record length each count as one recoverable error;
the copy stops when the count exceeds `ERRLVL` and the records written
so far stay (the caller's transaction decides). Test: `CPYF ERRLVL(1)`
with two duplicates and note the completion message counts.

**`CPYF FMTOPT(*CVTSRC)` sequence numbers.** Records are numbered
1.00, 2.00, ... and dated 0. Test: `CPYF` from a data file into a source
file and `DSPPFM` the sequence and date columns.

**`CPYTOIMPF` defaults.** Settled by the 2026-10-22 capture where the
kit exercises them: a null date or text field is written empty and
unquoted, a character field keeps its full length, dates and times
follow `DATFMT`/`TIMFMT`, and a hexadecimal (`H`) field's bytes are
written unconverted (`C1 C2 C3 C4` reads as `ÁÂÃÄ` in Latin-1), which
`CPYFRMIMPF` does not mirror: it converts the text into the field as
for a character field. The machine pads numbers to their field width
and writes `.00` for zero, which the comparer reads by value. Still
unseen: `RCDDLM(*EOR)`, `RMVBLANK(*NONE)` and `NULLS(*NO)`.

**`CPYTOIMPF` record order.** Settled by the pub400 capture: records are
written in arrival sequence, of a keyed physical file and of a keyed
logical file alike (`PRODUCT` and `PRDBYDESC` start with the first
record written, `ORDBYCUS` follows `ORDERS`' arrival). A join logical
file has no arrival sequence; the machine drives it from the primary
file through a keyed path over the primary whose first key is the join
field (`ORDJOIN` comes out in `ORDBYCUS` order: customer, then order
date descending), which is the optimizer's choice and is what the
export does here when such a path exists, else the primary's arrival.

**`TIMFMT(*USA)` keeps its seconds.** Settled by the capture: a `*USA`
time field exported with `TIMFMT(*ISO)` shows the seconds it was loaded
with. Here the field stores `hh:mm:ss` and renders `hh:mm AM` on the
way out of `CPYTOIMPF`, `DSPPFM` and SQL. What an RPG program sees in
the record buffer of a `*USA` field was settled on pub400 in Phase 12
(`b21usa/USA001`): the buffer holds `hh:mm AM` (`01:45 PM` for
`13:45:12`, `12:05 AM` for `00:05:59`, `12:00 PM` for `12:00:30`), so a
program-described read drops the seconds, and an externally described
field reads as that time with seconds 0 (`%CHAR(t : *ISO)` is
`13.45.00`, `%SUBDT(t : *SECONDS)` 0). QS/400's buffer still carries
`hh:mm:ss` (`known.txt` names `USA001`); BLOCKED(rel): the database
has to convert a `*USA` time field to `hh:mm AM` at the record buffer
(read) and back with seconds 0 (write), not done in this item.

**`DSPFFD` digits of a character field.** Settled: `WHFLDD` is 0 for a
character, hexadecimal, graphic, date, time or timestamp field, the
length being `WHFLDB`; the kit's `ffd.csv` says so.

**Record format level identifiers.** The machine's `RFID` is a hash of
its own (undocumented); ours is the SHA-256-based one of
`DB_FORMAT.md` §5. The kit reports the difference as a note. Test:
none settles an algorithm; a program whose `LVLCHK` was bound on the
machine fails its level check here.

**`CPYFRMIMPF` and `VARLEN`.** Trailing blanks of a `VARLEN` field are
dropped, so a `*FIXED` import gives the data length, not the column
width. An empty field is null when the field allows it, else zero or
blanks. Test: `*FIXED` import into a `VARLEN(20)` field, `DSPPFM` in hex.

**`CLRPFM` and `RGZPFM` allocation.** The member is allocated `*EXCL`
and the file `*SHRUPD`; `CPYF` holds the from-member `*SHRRD` and the
to-member `*SHRUPD` (`*EXCL` under `MBROPT(*REPLACE)`). The in-use
error carries CPF4128 like every allocation failure here; the machine
reports CPF3156 for `CLRPFM`. Test: `CLRPFM` while a program has the
member open.

**`CHGPF SRCFILE` with a changed record format.** The data is converted
through a copy, field by field by name as `CPYF FMTOPT(*MAP *DROP)` maps
it, new fields taking their defaults. Dependent logical files are
re-derived by field name in the same transaction (`db::chg::deps`): one
sharing the file's format takes the new format, one with fields of its
own keeps them; one whose key, select/omit or derived field uses a
dropped field, or a field whose type class changes, refuses the change.
Tests: `db::chgdeps`, `db::dsp` (`changes`).

**`DSPDBR` based-on members.** The relations come from each logical
member's based-on members, so an LF member over a named PF member shows
that member; `DSPFD TYPE(*JOIN)` shows the based-on files with the record
format they supply. Test: `DSPDBR` of an LF over `PF MBR(ARCH)`.

**`DSPPFM` of a logical member.** Shows the derived records in arrival
sequence of the first based-on member, select/omit applied, no deleted
slots. Test: `DSPPFM` of a select/omit LF on the machine.

**Source member dates.** `srcput` dates every record with the current
day as `yymmdd` and numbers from 1.00 in steps of 1.00. Test: `SEU` or
`CPYFRMSTMF` on the machine and `DSPPFM` the sequence column.

## Journaling

**Entry message IDs.** `ReceiverUsed` carries CPF701A, `ReceiverAttached`
CPF7022, `AlreadyJournaled` CPF7030, `NotJournaled` CPF7032,
`ObjectsJournaled` CPF7021, `NoReceiver` CPD9D0A (ours) and a bad range CPF7054,
all as placeholders. Test: provoke each on the machine and note the
escape message.

**Job names in entries.** An entry names the job whose change it
records; changes the console makes through its own database commands
(not a job's programs) say job `QS400`, user `QSECOFR` and the handle as
the number. The conformance diff masks these columns.

**`R DL` carries the deleted record.** The delete entry holds the image
of the record as it was, whatever `IMAGES` says, so a rollback can put it
back. Test: `DSPJRN` of a delete under `IMAGES(*AFTER)` and check the
entry-specific data length.

**`F MC` from a copy.** `CPYF MBROPT(*REPLACE)` clears the to-member
through the same path as `CLRPFM`, so it writes `F MC`; `RGZPFM` writes
`F MC`, one `R PT` per surviving record, then `F MR`. The machine writes
`F MR` alone. Test: `RGZPFM` of a journaled member, `DSPJRN`.

**Receiver swap at the threshold.** The threshold is checked before an
entry is written: when the attached receiver already holds at least
`THRESHOLD` KiB, `J NR` closes it, a receiver named by the trailing
digits plus one is created in its library and `J PR` opens it, and the
entry follows. `DLTRCV(*YES)` deletes a detached receiver at the next
swap once it has been saved; nothing saves one before Phase 9, so the
attribute has nothing to delete until then.
Test: `CHGJRN JRNRCV(*GEN)` name generation on the machine with `RCV9999`.

**Deleted receivers in the directory.** `DLTJRNRCV` leaves the journal's
directory entry; `DSPJRN` skips receivers that are gone. Test: `WRKJRNA`
after deleting the oldest receiver.

## Commitment control

**Cycle identifier.** The sequence number the first `C BC` of the cycle
takes in the first journal touched; a second journal joining the cycle
writes its own `C BC` with the same identifier. Test: a cycle over files
in two journals, `DSPJRN` both.

**Before images under commitment control.** An update under a cycle
journals `R UB` even for `IMAGES(*AFTER)`, so a rollback can undo it;
outside a cycle `*AFTER` files get no before image and `RMVJRNCHG` skips
their updates. Test: `DSPJRN` of an update under commitment control on
an `IMAGES(*AFTER)` file.

**Rollback entries.** Undoing a write deletes the record with `R DR`,
undoing an update writes `R BR` and `R UR`, undoing a delete writes
`R PT` with the rollback flag; then `C RB`. `APYJRNCHG` and `RMVJRNCHG`
flag what they write (bit 3) and skip flagged entries when run again.
Test: `DSPJRN` after `ROLLBCK` and after `RMVJRNCHG` on the machine.

**`ENDCMTCTL` with files open.** Settled on the primary (V7R1M0,
2026-11-03, `tools/conformance/probes/phase12/questions71b.tn`, captures in
`golden/verified/oracle71/questions/cmtctl-*`): after `STRCMTCTL` and
`OPNDBF ... COMMIT(*YES)` from Command Entry, with no change made,
`ENDCMTCTL` is refused with `CPF8355` (pending changes active), not
`CPF8367` (an operation that could not be done). QS/400 now sends
`CPF8355` while a path opened under the definition is open. A second
`ENDCMTCTL` then ended commitment control with no message: the open was
already gone (`CLOF` found no open of that ID; an `OPNDBF` from the
command line is scoped to its call level). With nothing open an
unfinished cycle is rolled back first.

**Lock levels.** `*CHG` locks records read for update and keeps changed
ones to the boundary; `*CS` locks every record read until the next read
and changed ones to the boundary; `*ALL` keeps every record read. On a
path opened for update the record is locked for update; on an input
path, and for an SQL query, `*ALL` takes a read lock instead
(`db::odp::locks`): other jobs read the record, at `*ALL` too, but a
lock for update waits for every other job's read lock (`01218`, then
`CPF5027` after `WAITRCD`; `SQL0913` in SQL), and a job's own read lock
gives way to its own update when no other job shares it. `*CS` input
paths and queries take no read locks (a record being changed is still
locked for update). The
record a path still holds at `COMMIT` is released too. Message IDs
CPF4293, CPF4328, CPF8350 and CPF8351 are placeholders. Test: `*CS` with
two jobs reading the same record.

**Recovery.** After an abnormal end every journal in every library is
scanned; a cycle with `C BC` and no `C CM` or `C RB` is rolled back from
its record entries and closed with `C RB`. `CMTBDY(*YES)` for
`APYJRNCHG`/`RMVJRNCHG` keeps only entries outside a cycle or in a cycle
that reached `C CM` or `C RB` within the range. Test: pull the power
mid-cycle, IPL, `DSPJRN`.

## SQL

**Reserved words as names.** A word in the parser's reserved list cannot
be an implicit correlation name or a bare column (`SELECT FROM` is a
syntax error); any word is accepted after `AS` or in double quotes. The
machine's list is longer. Test: `SELECT * FROM t order` on the machine.

**`IN` without a parenthesis.** `IN` starts a predicate only when `(`
follows, so `POSITION('a' IN name)` parses as the function's keyword
form. Test: none needed.

**`||` precedence.** `CONCAT` and `||` bind like `*` and `/`, above `+`
and `-`, as the DB2 reference orders them. Test: `SELECT 1 + 2 || '3'`
on the machine (a conversion error there confirms the grouping).

**Unsupported statements.** Common table expressions, `EXCEPT`,
`INTERSECT`, `CALL`, `SET TRANSACTION`, `CREATE SCHEMA ... AUTHORIZATION`,
LOB types, hidden columns and derived indexes answer SQLCODE -84
(SQLSTATE 42612). The machine would run them. Test: none.

**`CREATE SCHEMA`.** Makes the library, the journal `QSQJRN` and its
receiver `QSQJRN0001` in it; a table `CREATE TABLE` makes there is
journaled to `QSQJRN` with both images, as on the machine, so it takes
changes under commitment control at once. The machine also makes the
schema's catalog views and gives the library `TYPE(*PROD)`; QS/400's
catalog is `QSYS2`'s alone. A name that is taken is the store's
`SQL0901` (`58004`), not `SQL0601` (`42710`). Test:
`database/sql/tests/session.rs`, `create_schema_journals_its_tables`.

**Division and `AVG` scale.** The quotient keeps the larger operand
scale plus six decimals (at most 31), so `7 / 2` is `3.500000` and the
average of a `(9,2)` column has eight decimals. DB2 derives the scale
from the operand precisions. Test: `SELECT 7 / 2, AVG(bal)` on the
machine and compare the decimals.

**`date - date` with a short month.** The `yyyymmdd` duration borrows
from the months before the first date until the days are not negative,
so `2026-03-01 - 2025-12-31` is `129` (one month, 29 days). Test: the
same subtraction on the machine.

**`WITH DEFAULT` on dates and times.** The DDS gets `DFT('0001-01-01')`,
`DFT('00.00.00')` and the matching timestamp; DB2 uses the current
date and time. A `NOT NULL` column without any default refuses an
absent value with -407. Test: `CREATE TABLE t (d DATE NOT NULL WITH
DEFAULT)`, `INSERT INTO t DEFAULT VALUES`, `SELECT * FROM t`.

**Tables from SQL.** `CREATE TABLE` becomes DDS: `SMALLINT` is `B 4 0`,
`INTEGER` `B 9 0`, `BIGINT` `B 18 0`, `REAL` `F 9`, `DOUBLE` `F 17`,
`VARCHAR` is `VARLEN`, the record format is the table name plus `R`
(cut to 10) unless `RCDFMT` says otherwise, a name over 10 characters
needs `FOR SYSTEM NAME` or `FOR COLUMN`. `UNIQUE` constraints and
identity columns are refused with -84 for now. Test: `DSPFFD` of a table
created by SQL on the machine.

**Access path choice.** A dependent logical file serves a query when it
has one format, no select/omit, no `DYNSLT`, and every key field is a
base field of the same name and type; equality on leading keys scores
10, a range 5, a matching `ORDER BY` 3; the best candidate above zero
wins, else the table is read in arrival sequence. `EXPLAIN` shows the
choice. Test: none; the machine's optimizer is its own.

**Catalog classification.** `SYSTABLES.TABLE_TYPE` is `T` for a file
created by `CREATE TABLE`, `P` for a DDS physical file, `V` for a
`CREATE VIEW` file, `I` for a `CREATE INDEX` file and `L` for a DDS
logical file, told apart by the object text the SQL statements leave
(`SQL table`, `SQL view`, `SQL index`). A DDS keyed LF counts as an index
in `SYSINDEXES`. Primary keys appear as constraints named
`Q_<schema>_<table>_<column>_00001`. Test: `SELECT * FROM QSYS2.SYSTABLES`
on the machine for a DDS PF and an SQL table.

**Views.** `CREATE VIEW` builds a logical file with `RENAME` fields and
`S` lines for `AND`ed comparisons, `BETWEEN` and `IN` of a column
against a literal; a condition on a column the view does not select,
and anything else, is -84 because DDS cannot test a field outside the
format. `VIEW_DEFINITION` is null. Test: none.

**Cursors.** A cursor materializes its rows at `OPEN`; a non-`SCROLL`
cursor allows `FETCH NEXT` only, every other orientation is -501, and
so is a cursor used in the wrong state (the machine distinguishes -501,
-502, -504, -507 and -508). `WHERE CURRENT OF` works when the cursor reads
one table plainly. Test: `FETCH PRIOR` on a non-scroll cursor and
`UPDATE WHERE CURRENT OF` on a join cursor, note the codes.

**`RUNSQLSTM` listing.** Each statement prints its name and SQLCA line;
under `COMMIT(*CHG|*CS|*ALL)` the run ends with `COMMIT`, or `ROLLBACK`
when an error exceeded `ERRLVL`. The machine's spooled listing is laid
out differently. Test: none.

## Conformance kit

**Compared outputs.** `tools/conformance/db/expected/` holds the
2026-10-22 capture from IBM i 7.1, and from pub400.com (IBM i 7.5) the
files 7.1 could not make without an RPG compiler: `rla.csv`,
`dspjrn.csv` and the exports of `PRODUCT`, `ORDBYCUS`, `ORDJOIN` and
`PRDBYDESC` (`oracle/pub400/README.md`). `rla.log` is this
implementation's own text and `RLALOG` is not exported (it is the log
`rla.csv` holds). Every one of them matches. Journal entries compare on the record entries (`R`) only,
by type, object and count, since the machine's sequence numbers and its
`J` entries are its own. Field descriptions compare on name, type,
digits (0 for non-numeric), decimals, bytes, position and null
capability through the `QADSPFFD` columns; the level identifiers are
noted, not compared. Every data file and query the box produced
matches.

**The oracle program.** `RLATEST.RPGLE` is generated from the script. A
file the script opens for `UPDATE` is declared with `*delete` too, every
file with `alwnull(*usrctl)`, and a `WRITE` sets the null indicator of
every null-capable field it does not assign. `%status`, `%found`,
`%equal` and `%eof` are logged after every operation, a single key value
is passed as a key list (`(3)`: a bare literal must have the key
field's exact length), and a logical file whose format lists no fields
logs the fields of its `PFILE`. It compiled and ran on pub400 (7.5);
the commitment control entries above are not in the script and stay
open.

**Dates in the exports.** The machine's `CPYTOIMPF` writes dates in the
field's format unless `DATFMT` is given; the CL gives `*ISO` on every
file with a date or time, and the comparer compares dates as digits.

## Service console

**Stream files.** `CPYTOIMPF`, `CPYFRMIMPF`, `srcput`, `srcget`, `sqlrun`
and `rla` take a named `xfer` buffer in place of a stream file: text pushed
as a counted run of lines over the serial console (`xfer put NAME N`),
not the length-prefixed byte protocol first planned, because the serial
reader hands slic whole lines. Since Phase 10 `CPYTOIMPF TOSTMF` and
`CPYFRMIMPF FROMSTMF` take a path (a value with a `/`) as a stream file
of the job's IFS: the export is written in `STMFCCSID` (or `STMFCODPAG`;
`*STMF` is an existing file's tag, 1208 for a new one where IBM takes
one from the job), honouring `STMFOPT` (an empty file counts as absent)
and `STMFAUT`; the import reads the file in its tag or `FROMCCSID`. A
plain name is still an `xfer` buffer. `CPYTOSTMF` and `CPYFRMSTMF`
copy members to stream files and back (`ifs/ifscmd/src/stmf`). Test:
`ifs/ifscmd/tests/stmf.rs`.

**`OPNQRYF`.** `QRYSLT` (`*EQ` and the other operators, `*AND`, `*OR`,
`*NOT`, `*CT`, `%RANGE`, `%VALUES`, `%WLDCRD`, `%SST`) maps onto the
SQL executor; the selected records are put in `KEYFLD` order at open
time and left as the job's shared open data path, which a program's
`SHARE(*YES)` open reads and `CLOF` closes. `FORMAT`, `MAPFLD`,
`GRPFLD`, `JFLD` and `OPTIMIZE` are not taken. A record deleted after
the open is skipped; one changed is read as it is now. Test: `OPNQRYF`
then `CHGPF`-free changes by another job: does the machine's ODP show
them?

## Editing

Every item here is covered by the qdecimal oracle kit
(`tools/conformance/oracle/qdecimal`); the machine's `results.csv` settles it.

**Leading zero before the point in edit codes.** Suppressed: `%EDITC` of
0.05 with `J` gives `.05`, a zero balance `.00`.

**The stop position of an edit word.** The digit at the `0` stop prints
even when zero, so `'  0.  '` gives `0.56` for 0.56 and `'   .  '` gives
`   56` (the point is an insertion character in the suppressed region).

**Asterisks in an edit word.** Any `*` among the digit positions makes
asterisks the fill but does not stop suppression; `'**   '` with 12
gives `***12`.

**Floating currency in an edit word.** The `$` left of the stop gives its
position to the digits and lands just left of the first printed digit:
`'  ,  $0.  '` with 12345.67 gives `$12,345.67`.

**Floating minus (codes `N`-`Q`) with `*CURSYM`.** The minus goes left
of the symbol: `-$12.34`.

**`Z` of zero and `*ASTFILL` with a blank-balance code.** Both print
blanks.

**Edit code `Y` groups.** 7 digits is `nnn/nn/nn`; 8 digits is
`nn/nn/nnnn`, or `nnnn/nn/nn` under `DATEDIT(*YMD)`; 9 digits is
`nnn/nn/nnnn`, or `nnnnn/nn/nn` under `*YMD`.

**DATSEP/TIMSEP(*JOB) and REF in logical files.** `REF`, `REFFLD` and
file-level `CCSID` are not meaningful in an LF; `REFFLD` is rejected
(DDS0207), `REF` and `CCSID` are accepted and ignored.
