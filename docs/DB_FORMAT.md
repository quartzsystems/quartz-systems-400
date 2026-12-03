# QS/400 database: on-disk format

How `*FILE` objects, their members, record formats, records and access
paths lie in the object store. Written before the code; `database/db/tests/spec.rs`
checks the code's `Layout`s against the tables here the way
`storage/store/tests/spec.rs` checks `STORE_FORMAT.md`: every `### \`Name\` (N
bytes)` heading must match a `Layout`, and the `Offset`, `Size` and
`Field` columns must match its fields. Conventions are those of
`STORE_FORMAT.md` §0: little-endian page structures, big-endian tree
keys, CP037 text.

## 1. Objects

A database file is one `*FILE` object (type 0x0013) in a library. Its
attribute area holds `FileAttr`; its byte space holds the definition
area: the record formats as sections, the member table, and for a
physical file the dependents table.

Each member is one `*MBR` object (type 0x00FE) owned by the file: its
header's `library` field is the file's ID and it has no library
directory entry (STORE_FORMAT.md §9, owned objects). A physical member's
byte space holds the record slots; its header tree roots hold the access
path (slot 0) and the free-slot tree (slot 1). Deleting a file deletes
its members first.

A logical member holds no records: its byte space is empty and its
access path (header tree root slot 0) is over the records of the
based-on physical members named in its attribute area. Every physical
member keeps, in its file's dependents table, the logical members whose
paths it must maintain.

## 2. The file

### `FileAttr` (128 bytes)

At offset 0 of the attribute area (body offset 1024) of a `*FILE`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400DBF` |
| 8 | 2 | version | 1 |
| 10 | 1 | kind | 0 physical, 1 logical, 2 source physical |
| 11 | 1 | maint | `MAINT`: 0 `*IMMED`, 1 `*DLY`, 2 `*REBLD` |
| 12 | 1 | recover | `RECOVER`: 0 `*NO`, 1 `*AFTIPL`, 2 `*IPL` |
| 13 | 1 | share | `SHARE`: 0 `*NO`, 1 `*YES` |
| 14 | 2 | flags | bit 0 `REUSEDLT(*YES)`, bit 1 `FRCACCPTH(*YES)`, bit 2 `LVLCHK(*NO)`, bit 3 `ALWUPD(*NO)`, bit 4 `ALWDLT(*NO)`, bit 5 `ALLOCATE(*YES)`, bit 6 `DYNSLT`, bit 7 `JDFTVAL` |
| 16 | 4 | record_len | bytes of the longest record format |
| 20 | 2 | format_count | |
| 22 | 2 | member_count | entries used in the member table |
| 24 | 4 | max_members | `MAXMBRS`, 0 for `*NOMAX` |
| 28 | 4 | size_initial | `SIZE` records, 0 for `*NOMAX` |
| 32 | 4 | size_increment | `SIZE` increment |
| 36 | 4 | size_max_increments | `SIZE` number of increments |
| 40 | 2 | frcratio | `FRCRATIO`, 0 for `*NONE` |
| 42 | 2 | wait_file | `WAITFILE` seconds; 0 `*IMMED`, 0xFFFF `*CLS` |
| 44 | 2 | wait_rcd | `WAITRCD` seconds; 0 `*IMMED`, 0xFFFF `*NOMAX` |
| 46 | 2 | ccsid | file CCSID |
| 48 | 8 | expdate | `EXPDATE` as Unix seconds, 0 for `*NONE` |
| 56 | 8 | def_len | bytes of the byte space in use |
| 64 | 8 | formats_off | byte space offset of the format sections |
| 72 | 8 | formats_len | bytes of the format sections |
| 80 | 8 | members_off | byte space offset of the member table |
| 88 | 4 | member_cap | entries the member table has room for |
| 92 | 4 | dependent_count | entries used in the dependents table |
| 96 | 8 | dependents_off | byte space offset of the dependents table, 0 for none |
| 104 | 4 | dependent_cap | entries the dependents table has room for |
| 108 | 16 | journal | `ObjectId` of the journal the file is journaled to, none when zero |
| 124 | 2 | jrn_flags | bit 0 `IMAGES(*BOTH)`, bit 1 `OMTJRNE(*OPNCLO)` |
| 126 | 2 | reserved | 0 |

The member table is `member_cap` × `MemberEntry` at `members_off`, the
first `member_count` in use, in creation order: `*FIRST` is entry 0 and
`*LAST` entry `member_count - 1`. A table that is full is rewritten at
`def_len` with twice the capacity; the old table's bytes are left. The
dependents table at `dependents_off` works the same way.

### `MemberEntry` (48 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | name | CP037 |
| 10 | 10 | srctype | source type of a source member, blank otherwise |
| 20 | 2 | flags | reserved, 0 |
| 22 | 10 | reserved | 0 |
| 32 | 16 | object | `ObjectId` of the `*MBR` |

### `DependentEntry` (48 bytes)

A logical member whose access path a physical member of this file
maintains. Added by `ADDLFM` (and `CRTLF` with a member), removed by
`RMVM` and `DLTF` of the logical file.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 16 | lf_file | `ObjectId` of the logical file |
| 16 | 16 | lf_member | `ObjectId` of its member |
| 32 | 16 | base_member | `ObjectId` of the physical member it depends on |

### `AliasAttr` (64 bytes)

An SQL alias (`CREATE ALIAS`) is a `*FILE` of attribute `DDMF`, as
IBM i keeps one, with no byte space and no members. It names a file by
name, resolved each time the alias is used, so the file need not exist
when the alias is made. At offset 0 of its attribute area:

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400ALS` |
| 8 | 2 | version | 1 |
| 10 | 10 | library | CP037; blanks for the library list |
| 20 | 10 | file | CP037 |
| 30 | 10 | member | CP037; blanks for the first member |
| 40 | 24 | reserved | 0 |

## 3. Record formats

The format sections are a sequence of `Section` headers each followed by
its body. A `FORMAT` section is followed by its `FIELD` sections in
buffer order, its `KEY` sections in key order, and for a logical format
its `BASEDON` sections in file order, one `SOURCE` per field in buffer
order, its `SELOMIT` groups in source order and its `JOIN` sections in
source order; the next `FORMAT` section starts the next format.

### `Section` (8 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | tag | see below |
| 2 | 2 | reserved | 0 |
| 4 | 4 | len | bytes of the body that follows |

| Tag | Body | Meaning |
|---|---|---|
| 1 | `FormatEntry` | a record format |
| 2 | `FieldEntry` | a field of the preceding format |
| 3 | `KeyEntry` | a key field of the preceding format |
| 4 | `BasedOnEntry` | a based-on file of a logical format |
| 5 | `SourceEntry` | where a logical field's value comes from |
| 6 | `SelOmitGroup` | a select or omit group of a logical format |
| 7 | `JoinEntry` | a join specification of a join logical format |

### `FormatEntry` (96 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | name | CP037 |
| 10 | 13 | level_id | §5, ASCII hex |
| 23 | 1 | reserved | 0 |
| 24 | 2 | field_count | |
| 26 | 2 | key_count | 0 for arrival sequence |
| 28 | 4 | record_len | bytes of data per record |
| 32 | 2 | null_map_len | bytes of the null map per record, 0 when no field is null-capable |
| 34 | 2 | flags | bit 0 `UNIQUE`, bit 1 `*EXCNULL`, bits 2-3 duplicate order: 0 none, 1 `FIFO`, 2 `LIFO`, 3 `FCFO`; bit 4 join format |
| 36 | 2 | key_len | bytes of the encoded key, §6 |
| 38 | 8 | reserved2 | 0 |
| 46 | 50 | text | `TEXT`, CP037 |

### `FieldEntry` (384 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | name | CP037 |
| 10 | 1 | data_type | the type code, ASCII: a DDS letter `A H G O S P B F L T Z`, or for SQL-only types `E` `DECFLOAT`, `X` `BINARY` (`VARBINARY` with `VARLEN`), `N` `BOOLEAN`, `Q` `BLOB`, `C` `CLOB`, `J` `DBCLOB`; see §4 Field encodings |
| 11 | 1 | decimals | |
| 12 | 2 | flags | bit 0 `ALWNULL`, bit 1 `VARLEN`, bit 2 usage `B`, bit 3 SQL integer: a `B` field of SQL's `SMALLINT`, `INTEGER` or `BIGINT`, holding its 2, 4 or 8 bytes' whole range rather than its digits (its key part has 5, 10 or 19 digits) |
| 14 | 4 | length | characters or digits; a timestamp 19 or `20 + p`, `DECFLOAT` 16 or 34, a LOB its largest length |
| 18 | 4 | byte_len | bytes in the record, `VARLEN` prefix included |
| 22 | 4 | offset | byte offset in the record |
| 26 | 2 | ccsid | 0 for the file's |
| 28 | 1 | date_fmt | `DATFMT`: 0 `*ISO`, 1 `*USA`, 2 `*EUR`, 3 `*JIS`, 4 `*MDY`, 5 `*DMY`, 6 `*YMD`, 7 `*JUL`; 0 when not a date |
| 29 | 1 | date_sep | ASCII separator in effect, 0 when not a date |
| 30 | 1 | time_fmt | `TIMFMT`: 0 `*HMS`, 1 `*ISO`, 2 `*USA`, 3 `*EUR`, 4 `*JIS`; 0 when not a time |
| 31 | 1 | time_sep | ASCII separator in effect, 0 when not a time |
| 32 | 1 | precision | `FLTPCN`: 0 `*SINGLE`, 1 `*DOUBLE` |
| 33 | 1 | edit_code | `EDTCDE` letter, ASCII, 0 for none |
| 34 | 2 | varlen_alloc | `VARLEN` allocated length, 0 for none |
| 36 | 2 | null_index | bit in the null map, 0xFFFF when not null-capable |
| 38 | 50 | text | `TEXT`, CP037 |
| 88 | 30 | alias | `ALIAS` (an SQL column name), its first 30 characters, CP037 |
| 118 | 60 | colhdg | `COLHDG`, three CP037 lines of 20 |
| 178 | 1 | dft_kind | `DFT`: 0 none, 1 `*NULL`, 2 quoted, 3 hexadecimal, 4 numeric, 5 an SQL expression evaluated at insert (a special register) |
| 179 | 1 | dft_len | bytes used in `dft` |
| 180 | 64 | dft | the default: CP037 text, raw hex bytes, ASCII digits or ASCII SQL text; longer defaults are cut |
| 244 | 1 | identity | bit 0 an SQL identity column, bit 1 `GENERATED ALWAYS`, bit 2 `CYCLE` |
| 245 | 4 | id_start | `START WITH`, signed |
| 249 | 4 | id_incr | `INCREMENT BY`, signed |
| 253 | 3 | reserved | 0 |
| 256 | 98 | alias_rest | characters 31 to 128 of `ALIAS`, CP037, blank padded |
| 354 | 30 | reserved2 | 0 |

A `FIELD` section of 256 bytes, as files made before SQL names past 30
characters have, is the entry up to `reserved`: its `ALIAS` is the 30
characters at 88. DDS's `ALIAS` keyword takes 30 characters; an SQL
column name takes up to 128 (`CREATE TABLE` refuses a longer one with
`SQL0107`, SQLSTATE `42622`).

Validity keywords (`CHECK`, `VALUES`, `RANGE`, `COMP`) and `EDTWRD` are
not kept in the file, so `DSPFFD` does not show them (a deviation; the
layout is frozen for V1R1M0).

### `KeyEntry` (16 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | field | index of the field in the format |
| 2 | 2 | flags | bit 0 `DESCEND`, bits 1-3 transform: 0 `SIGNED`, 1 `UNSIGNED`, 2 `ABSVAL`, 3 `ZONE`, 4 `DIGIT`; bit 4 `NOALTSEQ` |
| 4 | 2 | key_off | offset of this field's part in the encoded key |
| 6 | 2 | key_len | bytes of this field's part, §6 |
| 8 | 8 | reserved | 0 |

### `BasedOnEntry` (32 bytes)

`PFILE` or `JFILE` file `index` of a logical format.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 16 | file | `ObjectId` of the physical file |
| 16 | 10 | format | its record format used, CP037 |
| 26 | 2 | index | position in the `PFILE`/`JFILE` list, from 0 |
| 28 | 4 | reserved | 0 |

### `SourceEntry` (variable)

One per field of a logical format, in buffer order. `names` are the
based-on fields: one for a plain or renamed field or an `SST`, the parts
in order for a `CONCAT`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | kind | 0 based-on field, 1 `CONCAT`, 2 `SST` |
| 1 | 1 | file | based-on file index |
| 2 | 2 | count | names that follow, 1 unless `CONCAT` |
| 4 | 2 | start | `SST` first position, 1-based; 0 otherwise |
| 6 | 2 | length | `SST` length; 0 otherwise |
| 8 | count × 10 | names | CP037 field names |

### `SelOmitGroup` (8 bytes)

An `S` or `O` statement and its AND conditions; `cond_count` ×
`SelOmitCondition` follow in the same section body.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | select | 1 select, 0 omit |
| 1 | 1 | all | 1 for `ALL` |
| 2 | 2 | cond_count | |
| 4 | 4 | reserved | 0 |

### `SelOmitCondition` (8 bytes)

Followed by `value_count` × `SelOmitValue`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | field | index of the field in the logical format |
| 2 | 1 | test | 0 `VALUES`, 1 `RANGE`, 2 `COMP` |
| 3 | 1 | op | `COMP` operator: 0 `EQ`, 1 `NE`, 2 `LT`, 3 `NL`, 4 `GT`, 5 `NG`, 6 `LE`, 7 `GE`; 0 otherwise |
| 4 | 2 | value_count | `RANGE` has 2, `COMP` 1 |
| 6 | 2 | reserved | 0 |

### `SelOmitValue` (variable)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | kind | 0 unquoted (a number or special value, ASCII), 1 quoted (CP037), 2 hexadecimal |
| 1 | 1 | reserved | 0 |
| 2 | 2 | len | bytes that follow |
| 4 | len | bytes | the literal as written |

### `JoinEntry` (variable)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | from | based-on file index |
| 1 | 1 | to | based-on file index |
| 2 | 2 | pair_count | `JFLD` pairs that follow |
| 4 | 1 | dupseq | 1 when `JDUPSEQ` is given |
| 5 | 1 | dupseq_descend | 1 for `*DESCEND` |
| 6 | 2 | reserved | 0 |
| 8 | 10 | dupseq_field | CP037, blank without `JDUPSEQ` |
| 18 | pair_count × 20 | pairs | from-file field name then to-file field name, CP037 |

## 4. The member

### `MbrAttr` (128 bytes)

At offset 0 of the attribute area of a `*MBR`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400MBR` |
| 8 | 2 | version | 1 |
| 10 | 2 | flags | bit 0 access path invalid (rebuild before use), bit 1 `REUSEDLT(*YES)`: deleted slots are reused |
| 12 | 4 | slot_len | bytes per record slot |
| 16 | 8 | record_count | active records |
| 24 | 8 | deleted_count | deleted records still holding a slot |
| 32 | 8 | slots | slots used; the next new record is RRN `slots + 1` unless a slot is reused |
| 40 | 8 | max_records | from `SIZE`, 0 for `*NOMAX` |
| 48 | 8 | increment_slots | slots added when the space grows, or an eighth of `slots` when that is more (the extents stay few) |
| 56 | 8 | path_entries | entries in the access path |
| 64 | 2 | key_len | encoded key bytes without the format tag and RRN tail, 0 for arrival sequence |
| 66 | 2 | format | index of the format the access path serves, 0xFFFF for a multi-format path |
| 68 | 2 | null_map_len | bytes of null map per record |
| 70 | 2 | base_count | logical member: based-on members that follow the attributes |
| 72 | 16 | file | `ObjectId` of the owning file |
| 88 | 8 | last_save | Unix seconds, 0 for never |
| 96 | 8 | last_restore | Unix seconds, 0 for never |
| 104 | 8 | identity_next | the next value of the format's identity column, signed; 0 when it has none |
| 112 | 16 | rebuild | `ObjectId` of the member a rebuild in progress writes this member's records into, all zeros when none (below) |

A logical member's based-on physical members follow at offset 128 of
the attribute area, `base_count` × `ObjectId`, one per format of the
logical file in format order (every format of a `PFILE` list uses its
first file). Header tree roots: slot 0 the access path (§6), slot 1 the
free-slot tree (`REUSEDLT(*YES)`): keys are RRNs of deleted slots, values
empty; slot 2 the LOB tree of a physical member (below); slot 3 the
constraint tree of a physical member whose file has unique, primary or
foreign keys (§8.1, `SqlConstraint`). A member made before constraints
has slot 3 empty, as a file without them does. Draft note: slot 3 was
unused before, and readers ignore a root slot they do not know, so
using it needs no version bump of this format.

**A rebuild beside the member.** A change of record format that
converts the records (`ALTER TABLE`, `CHGPF SRCFILE`) builds each
member anew beside the old one and switches at the end, so it can
commit in parts and a crash never loses records:

1. For each member a new `*MBR` is made, owned by the file and of the
   same name but not in the file's member table, with the new format's
   slot layout and the old member's size, `REUSEDLT`, identity counter,
   save dates, text and creation time; the old member's `rebuild`
   names it. This step and the first part of the copy commit together.
2. The records are read in batches, converted, and written into the new
   member (their LOB values copied into its LOB tree); parts commit
   between batches. Nobody reads the new member: it is in no table.
3. The switch, one transaction: each old member's `rebuild` is cleared,
   the old member deleted (its storage freed, as a member is), the
   member table names the new one, and the file's formats are replaced.

A rebuild that fails or is ended deletes the new members and clears
`rebuild`. One cut short by a crash leaves the old members and format
as they were, each naming its unfinished new member: the next format
change of the file, and the member's deletion (`RMVM`, `DLTF`,
`DROP`), delete it first. A reader ignores `rebuild`.

### `RecordSlot` (variable)

The member's byte space is `slots` slots of `slot_len` bytes from offset
0; slot `i` holds RRN `i + 1`. Slots cross page boundaries. `slot_len`
is `1 + record_len + null_map_len`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | status | 0 never written, 1 active, 2 deleted |
| 1 | record_len | record | the record, every field at its format offset; a `VARLEN` field is its 2-byte length then its bytes, blank padded to the maximum; a date or time field holds its text in the field's format, except that a `TIMFMT(*USA)` time holds `hh:mm:ss` (the machine keeps the seconds `hh:mm AM` has no room for) |
| 1 + record_len | null_map_len | null_map | bit `null_index` of each null-capable field set when it is null |

`BLOCKED(rel)` (performance only): a `VARLEN` field is stored at its maximum length; the
`ALLOCATE` length and an overflow extent are not used.

**Field encodings.** By the field's type code (`FieldEntry.data_type`):

- `A H G O`: the bytes, CP037 for text, blank (0x40) padded. `G` is two
  bytes per character: with CCSID 1200, 13488 or none, UTF-16BE padded
  with U+0020, and a `VARLEN` prefix counting characters (UTF-16
  units), as IBM's graphic fields; with another CCSID the bytes as
  given.
- `S P B F`: zoned, packed, binary (big-endian, two's complement) and
  IEEE binary floating point (big-endian), as `DECIMAL.md` §2. A `B`
  field with the SQL integer flag (`SMALLINT` `B 4,0`, `INTEGER` `B
  9,0`, `BIGINT` `B 18,0`) takes any value of its 2, 4 or 8 bytes, as
  IBM's SQL integers do; a DDS `B` field keeps its digits.
- `L T`: the text in the field's format. `Z`: `yyyy-mm-dd-hh.mm.ss`,
  then for a precision `p` above 0 a `.` and `p` digits: the field is
  `length` = 19 or `20 + p` bytes, 26 for DDS's `Z` (`p` 6). An SQL
  `TIMESTAMP(p)` has `p` 0 to 12; a file made before precisions existed
  is 26 bytes and reads as `p` 6.
- `E` (`DECFLOAT`): `length` 16 is IEEE 754 decimal64 (8 bytes), 34 is
  decimal128 (16 bytes), big-endian with a densely packed decimal
  coefficient (`DECIMAL.md` §9). The special values are stored as IEEE
  encodes them. A null field holds positive zero, exponent 0.
- `X` (`BINARY`, `VARBINARY` with `VARLEN`): the bytes, padded with 0x00
  (`BINARY` to `length`; `VARBINARY` past its 2-byte length). Its CCSID
  is 65535.
- `N` (`BOOLEAN`): one byte, 0xF1 true and 0xF0 false (as an RPG
  indicator holds `'1'` and `'0'`); a null field holds 0xF0.
- `Q C J` (`BLOB`, `CLOB`, `DBCLOB`): a 32-byte `LobRef`. `length` is
  the largest value in bytes (`BLOB`, `CLOB`) or UTF-16 characters
  (`DBCLOB`). A `CLOB` holds CP037 bytes, a `DBCLOB` UTF-16BE (CCSID
  1200), a `BLOB` bytes (CCSID 65535).

The SQL-only types (`E X N Q C J`) have no DDS letter: SQL's `CREATE
TABLE` makes them and a DDS reference (`REF`, `REFFLD`) copies them.

### `LobRef` (32 bytes)

A LOB field's bytes in the record, big-endian.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | length | bytes of the value |
| 4 | 1 | kind | 0 inline, 1 in the member's LOB tree |
| 5 | 3 | reserved | 0 |
| 8 | 24 | data | inline: the value's `length` bytes (at most 24), zero padded; in the tree: the LOB ID (8), then 16 bytes of 0 |

A value longer than 24 bytes is kept in the LOB tree of the physical
member that holds the record (header tree root slot 2): keys are
`(lob_id << 24) | chunk` as a big-endian `u64`, values the value's bytes
in chunks of 1024, the last one shorter. A new value takes the LOB ID
one above the largest in the tree (1 in an empty tree); an ID freed at
the top may be taken again. A record read through a logical member
finds its LOBs in its based-on physical member's tree.

When the old value of an update or a delete is freed:

- A file that is not journaled (and so under no commitment control) has
  no rollback or journal entry to want it back: the statement frees the
  old value's chunks in its own transaction, which a failure undoes.
- A journaled file keeps them: a rollback and a journal entry's before
  image name them, and `RMVJRNCHG` may put them back after a commit.
  `RGZPFM` frees every value no record names; changes cannot be
  removed or applied across a reorganization (its `MR` entry), as on
  IBM i.
- `CLRPFM` frees the tree.

A record names LOBs in its own member's tree, so `CPYF` puts each value
it copies into the to-member's tree (a LOB field copies only to a LOB
field, not with `FMTOPT(*NOCHK)` or `*CVTSRC`); `CPYTOIMPF` writes a
LOB's value (`CLOB` and `DBCLOB` as text, `BLOB` as hexadecimal) and
`CPYFRMIMPF` reads it into the member's tree. A journal entry's record
image names its LOBs in the member it came from.

## 5. Format level identifier

`fmt_level_id(fields)` is the first 52 bits of the SHA-256 of the
format's fields, each written as 20 bytes in buffer order: `name` (10,
CP037), the DDS type letter (1, ASCII), `length` (4, big-endian),
`decimals` (1), `ccsid` (2, big-endian, 0 when the file's), null-capable
(1) and `VARLEN` (1). The 52 bits are the 13 uppercase hexadecimal
digits the level check compares and `DSPFD` shows. The format name and
text are not part of it. Every path that makes a format (DDS, SQL DDL,
later RPG) calls the one function; the algorithm does not change within
V1R. IBM's identifier for the same DDS is a different, undocumented
hash (the 2026-10-22 capture shows `2D5B350355447` where this gives
`63630AC565408` for `CUSTOMER`); the kit reports the difference as a
note, and a program bound against a machine's level identifiers fails
its level check here.

## 6. Access paths

An access path is a B+tree owned by the member with `PathKey` keys and
empty values: the encoded key, for a multi-format path the format
number, then the RRN, big-endian, so equal keys keep arrival order and
every entry is unique in the tree.

### `PathKey` (variable)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | key_len | key | the encoded key, a shorter format's key padded with 0x00 in a multi-format path |
| key_len | 2 | format | format number in a multi-format path; absent in a single-format path |
| key_len + 2 | 8 | rrn | relative record number in the based-on member |

Byte order of the encoded key is the key order DDS asks for:

- Character, hexadecimal, graphic and DBCS-open fields: the bytes as
  stored, a `VARLEN` field at its maximum length blank padded (U+0020
  for a UTF-16 graphic field): `VARCHAR` compares with blanks added, as
  IBM's does. `ZONE`
  keeps the high nibble of each byte and `DIGIT` the low one. `ALTSEQ`
  is not applied (`DB_OPEN_QUESTIONS.md`).
- Zoned, packed and binary fields: 1 byte of sign then `length` digit
  bytes (an SQL integer: 5, 10 or 19). `SIGNED` (the default): 0x01 for negative, 0x02 for positive or
  zero; positive digits as `0x30 + d`, negative digits complemented as
  `0x39 - d` so larger magnitudes sort lower. `UNSIGNED` and `ABSVAL`:
  sign byte 0x02 and the digits of the magnitude.
- Float: 8 bytes, the IEEE double with the sign bit flipped when
  positive and every bit flipped when negative.
- Date: 8 ASCII digits `yyyymmdd` (`*JUL` as `yyyy0ddd`), a two-digit
  year read as 1940 to 2039; time: 6 ASCII digits `hhmmss` on the
  24-hour clock; timestamp: its stored bytes (19 to 32).
- `DECFLOAT`: 37 bytes. A class byte: 0x01 `-NaN`, 0x02 `-sNaN`, 0x03
  `-Infinity`, 0x04 negative, 0x05 zero, 0x06 positive, 0x07
  `Infinity`, 0x08 `sNaN`, 0x09 `NaN`; for a nonzero number the
  adjusted exponent plus 0x8000 (2, big-endian) and the coefficient's
  34 digits from the first nonzero one, zero filled on the right, one
  byte each; for a negative number those 36 bytes are complemented.
  Everything else is zeros. Equal values (`1.0`, `1.00`) have equal keys.
- `BINARY`: the bytes as stored. `VARBINARY`: its bytes padded with
  0x00 to the maximum length, then its length (2, big-endian), so
  `X'01'` sorts before `X'0100'` and neither equals the other: binary
  strings compare without padding, a shorter one first when it begins
  the longer (IBM's rule). A path made before the length was added
  must be rebuilt (recreate the index or file). `BOOLEAN`: its byte. A LOB cannot be
  a key field.
- A null-capable field is preceded by one byte: 0x00 when it holds a
  value, 0xFF when null, so null sorts high; a null field's digits or
  bytes are zeros.
- `DESCEND`: every byte of the field's part, the null byte included, is
  complemented.

`KeyEntry.key_len` is the part's length by these rules; `key_len` of the
format is their sum, and of a multi-format member the largest format's.
The sum is at most 2000 bytes, DDS's own limit; with the tail the tree
key is at most 2010 of the store's 2048.

**Maintenance.** With `MAINT(*IMMED)` every write, update and delete of
a physical record changes the member's own path and every dependent
logical member's path in the same transaction, after `UNIQUE` is
checked on each path that asks for it (`*INCNULL` compares nulls equal;
`*EXCNULL` never counts a key with a null field as a duplicate). With
`*DLY` or `*REBLD` the dependent path is marked invalid instead (flag
bit 0 of its `MbrAttr`) and is rebuilt by bulk load at the next open
(`*DLY`) or when a keyed open asks for it (`*REBLD`); a rebuild reports
progress per based-on record.

**Builds in steps.** A build first frees the old tree and stores the
member with no root and the invalid bit set. The keys are sorted in
runs as the records are read, then merged into a bulk load (leaves
about 90% full, as before). A build that may pause publishes the tree
so far before each pause: the open leaf is written and the nodes of
the right edge are written to pages of their own (freed at the next
publish), and the root goes in the member's header slot 0 with the
invalid bit still set. A build cut short leaves that tree; the next
rebuild frees it from that root like any old tree. Only the finished
build clears the bit.

**Unique keys at a build.** A path built from the records (a new
logical member, `CRTLF`, `ADDLFM`, `CREATE INDEX`, a `UNIQUE`
constraint's index, a rebuild at open) checks `UNIQUE` by the same rule
before its entries go in: two records whose keys count (`*INCNULL`: all
of them, nulls equal; `*EXCNULL`: those without a null key field) with
the same key bytes refuse the build with `CPF5090` (`SQL0603` in SQL,
`SQLSTATE` 23515). The path is left marked invalid and holds nothing new;
`CRTLF`, `CREATE INDEX` and the constraint delete the file they made, so
nothing of them stays.

**Logical records.** A logical format's record is derived from the
based-on record field by field: a based-on field's value converted to
the logical field's type and length, a `CONCAT` as the parts' bytes in
order (zoned parts keep the sign of the last), an `SST` as the slice;
a null based-on field makes a null logical field. Select/omit groups are
tried in order: a group whose conditions all hold (or `ALL`) decides;
when none applies the record is selected if the last group is an omit
and omitted if it is a select. Without `DYNSLT` only selected records
enter the path; with it every record does and the test is applied on
read. Join formats take their key and their path from the primary file,
one entry per primary record; a read expands the entry into one record
per matching secondary record, the secondaries read then (through their
own path when it leads with the `JFLD` fields), `JDFTVAL` keeping an
unmatched primary record with zero and blank secondary fields. A
select/omit test on a secondary field runs at read time.

## 7. Journals

A journal is a `*JRN` object (type 0x0018) and a receiver a `*JRNRCV`
(type 0x0019), both ordinary library objects in the ASP of the data they
journal. The journal's attribute area holds `JrnAttr`; its byte space
holds the receiver directory (`receiver_cap` × `RcvDirEntry` at
`dir_off`) and the journaled objects (`object_cap` × `JrnObjEntry` at
`obj_off`). Both tables grow like the member table: rewritten at
`def_len` with twice the capacity.

A receiver's attribute area holds `RcvAttr`; its byte space is the
entries, back to back, `bytes_used` of it in use. An entry is never
changed once written. Receivers form a chain through `prev` and `next`;
the directory lists them oldest first. Entries are numbered once per
journal (`next_seq`) and a receiver holds a contiguous range
(`first_seq` to `last_seq`).

Every entry is written in the transaction that made the change it
describes, so the journal and the data commit together.

### `JrnAttr` (128 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400JRN` |
| 8 | 2 | version | 1 |
| 10 | 2 | flags | bit 0 `MNGRCV(*SYSTEM)`, bit 1 `DLTRCV(*YES)`, bit 2 `MINENTDTA`, bit 3 `FIXLENDTA` |
| 12 | 2 | rcvsizopt | `RCVSIZOPT` flags, kept |
| 14 | 2 | reserved | 0 |
| 16 | 8 | next_seq | sequence number of the next entry |
| 24 | 16 | attached | `ObjectId` of the attached receiver, none when zero |
| 40 | 4 | receiver_count | entries used in the receiver directory |
| 44 | 4 | receiver_cap | entries the directory has room for |
| 48 | 8 | dir_off | byte space offset of the directory |
| 56 | 4 | object_count | journaled objects |
| 60 | 4 | object_cap | entries the object table has room for |
| 64 | 8 | obj_off | byte space offset of the object table |
| 72 | 8 | def_len | bytes of the byte space in use |
| 80 | 48 | reserved2 | 0 |

### `RcvDirEntry` (32 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 16 | receiver | `ObjectId` of the `*JRNRCV` |
| 16 | 1 | status | 0 empty, 1 attached, 2 online, 3 saved |
| 17 | 1 | flags | bit 0 `*PARTIAL`: the chain is broken before this receiver |
| 18 | 6 | reserved | 0 |
| 24 | 8 | attached | Unix seconds |

### `JrnObjEntry` (32 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 16 | object | `ObjectId` of the journaled object |
| 16 | 2 | object_type | its type code |
| 18 | 1 | images | 1 `IMAGES(*AFTER)`, 2 `IMAGES(*BOTH)` |
| 19 | 1 | flags | bit 0 `OMTJRNE(*OPNCLO)` |
| 20 | 4 | reserved | 0 |
| 24 | 8 | started | journaling started, Unix seconds |

### `RcvAttr` (128 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400RCV` |
| 8 | 2 | version | 1 |
| 10 | 1 | status | 0 empty, 1 attached, 2 online, 3 saved |
| 11 | 1 | flags | reserved, 0 |
| 12 | 4 | reserved | 0 |
| 16 | 16 | journal | `ObjectId` of the journal, none before the first attach |
| 32 | 8 | first_seq | first sequence number held, 0 when empty |
| 40 | 8 | last_seq | last sequence number held |
| 48 | 8 | entry_count | entries held |
| 56 | 8 | bytes_used | bytes of entries |
| 64 | 4 | threshold_kb | `THRESHOLD` in KiB, 0 for `*NONE` |
| 68 | 4 | reserved2 | 0 |
| 72 | 8 | attached | Unix seconds |
| 80 | 8 | detached | Unix seconds, 0 while attached |
| 88 | 16 | prev | previous receiver in the chain, none when zero |
| 104 | 16 | next | next receiver in the chain |
| 120 | 8 | reserved3 | 0 |

### `EntryHeader` (128 bytes)

Followed by `data_len` bytes of entry-specific data. The fields are
those IBM's `QjoRetrieveJournalEntries` returns; names in CP037.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | len | bytes of the whole entry, header included |
| 4 | 8 | seq | sequence number |
| 12 | 1 | code | journal code: `J`, `F`, `R`, `C`, `U`, `T` |
| 13 | 2 | type | entry type, two letters |
| 15 | 1 | flags | bit 0 in a commit cycle, bit 1 minimized image, bit 2 written for a rollback, bit 3 written by `APYJRNCHG`/`RMVJRNCHG` |
| 16 | 8 | time | Unix seconds |
| 24 | 4 | micros | microseconds within the second |
| 28 | 4 | job_number | |
| 32 | 10 | job_name | |
| 42 | 10 | job_user | |
| 52 | 10 | program | |
| 62 | 10 | library | of the object, blank when none |
| 72 | 10 | object | |
| 82 | 10 | member | blank when none |
| 92 | 2 | object_type | type code |
| 94 | 2 | reserved | 0 |
| 96 | 8 | count | count or relative record number |
| 104 | 8 | commit_cycle | 0 outside commitment control |
| 112 | 4 | data_len | |
| 116 | 12 | reserved2 | 0 |

Record-level entries (`R`) carry a record image: a 4-byte record length,
a 2-byte null map length, the record, the null map. `R PT` holds the
record written, `R UB` the record before an update (under
`IMAGES(*BOTH)`), `R UP` the record after, `R DL` the record deleted.
`J PR` and `J NR` name the previous and next receiver in `object`.
File-level entries (`F`) carry no data.

## 8. SQL information

SQL attributes the DDS-shaped structures above cannot hold live beside
them: an object's in a `*SQLINF` it owns (`docs/STORE_FORMAT.md` §8,
the header's `sql` link), a library's SQL names in its name index. A
format 1 object has neither; it gains them the first time SQL gives it
an attribute, so no conversion runs. The entry bodies are a draft until
the SQL completion work freezes them (`docs/SQL.md`); a reader skips a
tag it does not know.

### 8.1 `*SQLINF`

The attribute area holds `SqlInfAttr`; the byte space holds
`entry_count` entries, each an `SqlEntry` header followed by its body.

### `SqlInfAttr` (32 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | `QS400SQI` |
| 8 | 2 | version | 1 |
| 10 | 1 | kind | 1 table, 2 view, 3 index, 4 alias, 5 procedure, 6 function, 7 trigger, 8 sequence, 9 global variable, 10 user-defined type, 11 materialized query table, 12 schema (only in a saved library's `sqlinf` part), 13 program made with embedded SQL, 14 a database file SQL did not make (it keeps a long comment) |
| 11 | 1 | reserved | 0 |
| 12 | 4 | entry_count | |
| 16 | 8 | body_len | bytes of the byte space in use |
| 24 | 8 | reserved2 | 0 |

### `SqlEntry` (8 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | tag | below |
| 2 | 2 | reserved | 0 |
| 4 | 4 | len | bytes of the body that follows |

| Tag | Body |
|---|---|
| 1 `NAME` | the SQL name, UTF-8, as stored in the catalogs (ordinary names upper case) |
| 2 `TEXT` | the definition statement as given, UTF-8 |
| 3 `COLUMN` | one column's SQL attributes |
| 4 `CONSTRAINT` | one constraint of the table |
| 5 `TRIGGER` | one trigger of the table |
| 6 `SEQUENCE` | a sequence's or identity column's attributes and state |
| 7 `ROUTINE` | a procedure's or function's attributes |
| 8 `PARM` | one routine parameter |
| 9 `VARIABLE` | a global variable's attributes |
| 10 `TYPE` | a user-defined type's attributes |
| 11 `INDEX` | an index's sparse condition, key expressions and `INCLUDE` columns |
| 12 `DEPENDENCY` | one object this one depends on |
| 13 `VIEW` | a view's attributes and query text |
| 14 `OPTIONS` | the `SET OPTION` values a routine or trigger was made with; a program's precompile options |
| 15 `STATEMENT` | one embedded statement of a program (kind 13 `PROGRAM`) |
| 16 `COLTYPE` | one column of a distinct type: the field and its type (a table's or view's) |
| 17 `COLSTATS` | one column's statistics of one member of a physical file |
| 18 `COMMENT` | a long comment (`COMMENT ON`) of the object or one of its columns |
| 19 `TABLE` | a table's SQL attributes (`VOLATILE`, row and column access control) |
| 20 `TEMPORAL` | a table's system-time columns, `SYSTEM_TIME` period and history table |
| 21 `HISTORY` | on a history table: the table it keeps the history of |
| 22 `CONTROL` | one row permission or column mask of a table |

A schema keeps its SQL name only in QSYS's name index (a `*LIB` owns
no `*SQLINF`). An object keeps a `NAME` entry only when its SQL
name is not its system name; it is the key of its entry in the name
index (§8.2), which the database drops as the object goes.

### `SqlView` (variable)

The `VIEW` entry of a view whose query runs as a query (a view the
select/omit rules of a logical file can say keeps none: its logical
format is the definition). `columns` are `column_count` names, each a
2-byte length and UTF-8.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | check_option | 0 none, 1 `CASCADED`, 2 `LOCAL` |
| 1 | 1 | flags | bit 0 read only, bit 1 the query is in system naming |
| 2 | 2 | column_count | |
| 4 | 4 | query_len | |
| 8 | variable | query | the query after `AS`, UTF-8 |
| 8 + query_len | variable | columns | the view's column names |

### `SqlIndex` (variable)

The `INDEX` entry. `keys` are `key_count` entries of a 1-byte kind (0 a
column, 1 an expression), a 1-byte `DESC` flag, a 2-byte length and the
column's SQL name or the expression's text; `includes` are
`include_count` 2-byte lengths and texts.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | flags | bit 0 `UNIQUE WHERE NOT NULL`, bit 1 `ENCODED VECTOR` |
| 1 | 1 | reserved | 0 |
| 2 | 2 | key_count | |
| 4 | 2 | include_count | |
| 6 | 2 | reserved2 | 0 |
| 8 | 4 | where_len | 0 for no `WHERE` |
| 12 | variable | where | the sparse condition, UTF-8 |
| 12 + where_len | variable | keys | the keys as written |
| — | variable | includes | `INCLUDE` aggregates |

### `SqlComment` (variable)

The `COMMENT` entry: one long comment, the object's own or a column's,
as `LONG_COMMENT` in the catalogs shows it. An empty comment keeps no
entry.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | column | CP037 system name of the column; blanks for the object |
| 10 | 2 | reserved | 0 |
| 12 | variable | text | the comment, UTF-8, up to 2000 characters |

### `SqlDependency` (32 bytes)

The `DEPENDENCY` entry: one object a view depends on, by name.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | type_code | the store's type |
| 2 | 2 | reserved | 0 |
| 4 | 10 | library | CP037 |
| 14 | 10 | name | CP037 system name |
| 24 | 8 | reserved2 | 0 |

### `SqlTable` (8 bytes)

The `TABLE` entry: a table's SQL attributes. A table without one has
them all off.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | flags | bit 0 `VOLATILE`, bit 1 row access control active, bit 2 column access control active; the other bits 0, kept by a reader that does not know them |
| 2 | 6 | reserved | 0 |

### `SqlTemporal` (64 bytes)

The `TEMPORAL` entry of a table with system-time columns. A column is
its CP037 system name, blanks for none. The database stamps the three
columns of every record a change writes and, while versioning is on,
writes the history rows of updates and deletes (`db::temporal`).

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | row_begin | the `ROW BEGIN` column |
| 10 | 10 | row_end | the `ROW END` column |
| 20 | 10 | trans_start | the `TRANSACTION START ID` column |
| 30 | 1 | flags | bit 0 `PERIOD SYSTEM_TIME` defined, bit 1 versioning on, bit 2 `ON DELETE ADD EXTRA ROW`; other bits 0, ignored by a reader |
| 31 | 1 | reserved | 0 |
| 32 | 10 | history_library | the history table's library (bit 1), else blanks |
| 42 | 10 | history_file | the history table, else blanks |
| 52 | 12 | reserved2 | 0 |

### `SqlHistory` (32 bytes)

The `HISTORY` entry of a history table while versioning is on.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | library | the versioned table's library, CP037 |
| 10 | 10 | file | the versioned table |
| 20 | 12 | reserved | 0 |

### `SqlControl` (variable)

The `CONTROL` entry: one row permission (`kind` 1) or column mask (2)
of the table that holds it. Integers are little-endian; names CP037.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | kind | 1 permission, 2 mask |
| 1 | 1 | flags | bit 0 `ENABLE`, bit 1 implicit (the default permission row access control makes) |
| 2 | 10 | column | a mask's column (system name), blanks for a permission |
| 12 | 10 | schema | the library the permission or mask is in |
| 22 | 2 | name_len | bytes of its SQL name |
| 24 | 2 | corr_len | bytes of the table's correlation name, 0 for none |
| 26 | 2 | reserved | 0 |
| 28 | 4 | rule_len | bytes of the rule |
| 32 | 10 | owner | its owner |
| 42 | 6 | reserved2 | 0 |
| 48 | 8 | created | Unix seconds |
| 56 | 8 | altered | Unix seconds, 0 for never |
| 64 | variable | texts | the name, the correlation name, then the rule (the search condition or the `CASE` expression as written), UTF-8 |

The bodies of the tags SQL completion has defined so far follow; a tag
not described here is still a draft.

### `SqlConstraint` (variable)

The body of a `CONSTRAINT` entry: one constraint of a physical file
(`ADDPFCST`, SQL's `CONSTRAINT` clauses), or, on a parent file, the
back reference of a dependent file's referential constraint (kind 5).
The parts follow the fixed 48 bytes in this order: `name_len` bytes of
the SQL name (UTF-8), `col_count` × 10 bytes of CP037 field names (the
key, the foreign key, or the fields a check reads), `other_name_len`
bytes of UTF-8 (a referential constraint's parent key constraint; a
back reference's dependent constraint), `text_len` bytes of the check
condition as the catalogs show it (UTF-8), and `program_len` bytes of
the compiled condition (below).

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | kind | 1 `*UNQCST`, 2 `*PRIKEY`, 3 `*CHKCST`, 4 `*REFCST`, 5 dependent (the back reference on the parent) |
| 1 | 1 | state | bit 0 disabled, bit 1 check pending |
| 2 | 1 | delete_rule | 0 `NO ACTION`, 1 `RESTRICT`, 2 `CASCADE`, 3 `SET NULL`, 4 `SET DEFAULT` |
| 3 | 1 | update_rule | 0 `NO ACTION`, 1 `RESTRICT` |
| 4 | 2 | number | the constraint's number in the member's constraint tree, unique in the file; 0 for kinds 3 and 5 |
| 6 | 2 | col_count | field names in the parts |
| 8 | 16 | other | `ObjectId`: kind 4 the parent file, kind 5 the dependent file |
| 24 | 2 | name_len | |
| 26 | 2 | other_name_len | |
| 28 | 4 | text_len | |
| 32 | 4 | program_len | 0 unless kind 3 |
| 36 | 12 | reserved | 0 |
| 48 | variable | parts | as above |

**The constraint tree.** A physical member's header tree root slot 3
holds one B+tree of `PathKey`s (§6, single format) for all the file's
unique, primary and foreign keys: each key is the constraint's
`number`, 2 bytes big-endian, then the key fields' parts encoded as §6
encodes them without a null-capable field's null byte, zero padded to
the longest constraint key. A foreign key with a null part has no
entry; a unique key with a null part has one but is never a duplicate
(nulls are not equal). The tree is rebuilt whenever a constraint is
added or removed or the format changes.

**A check program** is a prefix tree, each node a code byte then its
operands: 1 field (10 bytes CP037 name), 2 number (2-byte length,
ASCII digits), 3 float (8 bytes, IEEE little-endian), 4 string (2-byte
length, UTF-8), 5 `NULL`, 6 minus (one node), 7 arithmetic (operator 0
`+` 1 `-` 2 `*` 3 `/`, two nodes), 8 `||` (two), 9 comparison (operator
0 `=` 1 `<>` 2 `<` 3 `<=` 4 `>` 5 `>=`, two), 10 `AND` (two), 11 `OR`
(two), 12 `NOT` (one), 13 `IS NULL` (negated byte, one), 14 `BETWEEN`
(negated byte, three), 15 `IN` (negated byte, 2-byte count, the value,
then count nodes), 16 `LIKE` (negated byte, has-escape byte, two or
three nodes), 17 function (function byte: 0 `UPPER`, 1 `LOWER`, 2
`LENGTH`, 3 `SUBSTR`, 4 `TRIM`, 5 `LTRIM`, 6 `RTRIM`, 7 `ABS`, 8 `MOD`, 9
`COALESCE`; argument count byte; the arguments).

### `SqlColumn` (variable)

The body of a `COLUMN` entry on a table: what one column's definition
says beyond its `FieldEntry`. The full identity attributes live here
(the field keeps what its four-byte `id_start` and `id_incr` hold); the
counter is the member's `identity_next`, 8 bytes, so an identity range
stays within 19 digits. Integers are signed little-endian.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | field | the field's system name, CP037 |
| 10 | 1 | kind | 0 nothing generated, 1 identity, 2 row change timestamp, 3 generated expression (refused, not written), 4 auditing column |
| 11 | 1 | flags | bit 0 `GENERATED ALWAYS`, bit 1 `CYCLE`, bit 2 `ORDER`, bit 3 `IMPLICITLY HIDDEN`, bit 4 `block_end` is set |
| 12 | 4 | cache | `CACHE n`, 0 for `NO CACHE` |
| 16 | 16 | start | `START WITH` |
| 32 | 16 | increment | `INCREMENT BY` |
| 48 | 16 | min | `MINVALUE` |
| 64 | 16 | max | `MAXVALUE` |
| 80 | 2 | text_len | bytes of `text` |
| 82 | 16 | block_end | identity: the last value of the block of `cache` values IBM would hold now (an `ALTER` without `RESTART` goes on after it) |
| 98 | 30 | reserved | 0 |
| 128 | variable | text | kind 4: what it records, as IBM writes it (`DATA CHANGE OPERATION`, `SESSION_USER`, ...), UTF-8 |

### `SqlSequence` (128 bytes)

The body of the `SEQUENCE` entry of a sequence's `*DTAARA` (kind 8):
its attributes and the value the next `NEXT VALUE` gives, changed in
the statement's transaction.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | data_type | 1 `SMALLINT`, 2 `INTEGER`, 3 `BIGINT`, 4 `DECIMAL`, 5 `NUMERIC` |
| 1 | 1 | flags | bit 0 unused, bit 1 `CYCLE`, bit 2 `ORDER`, bit 3 exhausted: the range is used up, bit 4 `block_end` is set |
| 2 | 1 | precision | digits of a `DECIMAL` or `NUMERIC` sequence, 0 otherwise |
| 3 | 1 | reserved | 0 |
| 4 | 4 | cache | `CACHE n`, 0 for `NO CACHE` |
| 8 | 16 | start | `START WITH` |
| 24 | 16 | increment | `INCREMENT BY` |
| 40 | 16 | min | `MINVALUE` |
| 56 | 16 | max | `MAXVALUE` |
| 72 | 16 | next | the next value; the last value given once exhausted |
| 88 | 16 | block_end | the last value of the block of `cache` values IBM would hold now; `SYSSEQUENCES.MAXASSIGNEDVAL` |
| 104 | 24 | reserved2 | 0 |

### `SqlTrigger` (variable)

The body of a `TRIGGER` entry: one trigger of a physical file
(`ADDPFTRG`, SQL's `CREATE TRIGGER`), or an `INSTEAD OF` trigger of an
SQL view (in the view's `*SQLINF`; V1R2M0 writes them, in the same
layout), kept in the order added. The parts
follow the fixed 72 bytes: `name_len` bytes of the trigger name (UTF-8),
`col_count` × 10 bytes of CP037 field names (SQL's `UPDATE OF`),
`definer_len` bytes of the profile that added it and `text_len` bytes of
its `LABEL ON` text (both UTF-8). Names of 10 bytes are CP037.

An SQL trigger's entry goes on past the parts with its definition (an
entry that ends after the parts has none): seven strings, each a 4-byte
length and UTF-8 (the `OLD`, `NEW`, `OLD TABLE` and `NEW TABLE`
correlation names, the `WHEN` condition and the triggered statement as
the catalogs show them, and the `COMMENT ON` text); a 2-byte count of
column uses, each 30 bytes (library, file and column, the
`SYSTRIGCOL` rows); and a 2-byte count of the tables the statement
names, each 20 bytes (library and file, the `SYSTRIGDEP` rows). The
trigger's name is in its schema's name index (triggers' space) standing
for the table, with the trigger program's name.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | time | 1 `*BEFORE`, 2 `*AFTER`, 3 `INSTEAD OF` |
| 1 | 1 | event | 1 `*INSERT`, 2 `*DELETE`, 3 `*UPDATE`, 4 `*READ` (the trigger buffer's digit) |
| 2 | 1 | flags | bit 0 disabled, bit 1 inoperative, bit 2 `ALWREPCHG(*YES)`, bit 3 an SQL trigger, bit 4 `SECURED` (V1R2M0; 0 before) |
| 3 | 1 | update_condition | 0 not an update trigger, 1 `*ALWAYS`, 2 `*CHANGE` |
| 4 | 1 | threadsafe | 0 `*UNKNOWN`, 1 `*YES`, 2 `*NO` |
| 5 | 1 | mt_action | 0 `*SYSVAL`, 1 `*MSG`, 2 `*NORUN`, 3 `*RUN` |
| 6 | 1 | mode | 0 `DB2ROW`, 1 `DB2SQL` |
| 7 | 1 | orientation | 0 `FOR EACH ROW`, 1 `FOR EACH STATEMENT` |
| 8 | 4 | number | `ACTION_ORDER`: the file's count of triggers added when this one was |
| 12 | 4 | issued | the count when the entry was last written; a replace (`RPLTRG(*YES)`) keeps `number` and uses a count, so the next trigger's number is one past the largest `number` or `issued` |
| 16 | 10 | program_lib | the trigger program's library |
| 26 | 10 | program | the trigger program |
| 36 | 10 | trigger_lib | the library of the trigger's name (`TRGLIB`) |
| 46 | 2 | name_len | |
| 48 | 8 | created | Unix seconds |
| 56 | 2 | col_count | |
| 58 | 2 | definer_len | |
| 60 | 2 | text_len | |
| 62 | 10 | reserved | 0 |
| 72 | variable | parts | as above |

Integers are little-endian. Only enabled triggers fire; a member loads
them as it opens (`db::trg::Active`), so a trigger is added, removed or
changed only while nobody has the file open.

A trigger with `OLD TABLE` or `NEW TABLE` names keeps no table of its
own: its transition tables are physical files in the calling job's
`QTEMP`, `QT`, seven base-36 characters of an FNV-1a hash of the
program's library and name, and `O` or `N` (`db::trg::transition`), made
with the subject's fields as the trigger is created and filled before
each call. A view's `INSTEAD OF` trigger's buffer has the view's format
with every field null-capable.

### `SqlRoutine` (variable)

The `ROUTINE` entry: a procedure's or function's attributes. A
`*SQLINF` may hold several routines (external routines over one
program); each `ROUTINE` entry is followed by its `PARM` entries and its
`OPTIONS`. `strings` are the entry name, the specific name, the routine
name, the source of a sourced function, the `CREATE` statement and the
routine body, UTF-8, in that order and of the lengths given.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | routine_type | 1 procedure, 2 function |
| 1 | 1 | language | 1 SQL, 2 RPGLE, 3 RPG, 4 CL, 5 C, 6 COBOL, 7 COBOLLE, 8 JAVA, 9 PLI |
| 2 | 1 | style | 1 SQL, 2 GENERAL, 3 GENERAL WITH NULLS, 4 DB2GENERAL, 5 JAVA, 6 DB2SQL |
| 3 | 1 | access | 1 NO SQL, 2 CONTAINS SQL, 3 READS SQL DATA, 4 MODIFIES SQL DATA |
| 4 | 1 | body | 1 SQL, 2 external, 3 sourced |
| 5 | 1 | function_type | 0 not a function, 1 scalar, 2 table |
| 6 | 2 | flags | bit 0 deterministic, 1 commit on return, 2 program type sub, 3 returns null on null input, 4 no external action, 5 not fenced, 6 allow parallel, 7 final call, 8 dbinfo, 9 new savepoint level, 10 default special registers |
| 8 | 2 | result_sets | `DYNAMIC RESULT SETS` |
| 10 | 2 | parm_count | parameters among the `PARM` entries |
| 12 | 4 | scratchpad | its length, 0 for none |
| 16 | 8 | created | Unix seconds |
| 24 | 10 | program_library | CP037; `*LIBL` for an unqualified external name |
| 34 | 10 | program | CP037 |
| 44 | 2 | entry_len | a service program's procedure |
| 46 | 2 | specific_len | |
| 48 | 2 | name_len | |
| 50 | 2 | sourced_len | `SCHEMA.SPECIFIC` of a sourced function's source |
| 52 | 4 | text_len | |
| 56 | 4 | body_len | |
| 60 | 4 | reserved | 0 |
| 64 | variable | strings | |

### `SqlParm` (variable)

The `PARM` entry: one parameter, a table function's result column or a
scalar function's result.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | ordinal | from 1 |
| 2 | 1 | mode | 1 IN, 2 OUT, 3 INOUT |
| 3 | 1 | role | 0 parameter, 1 result column, 2 result |
| 4 | 2 | name_len | 0 for a parameter without a name |
| 6 | 2 | type_len | |
| 8 | variable | name | UTF-8 |
| — | variable | type | the type as SQL writes it, UTF-8 (`DECIMAL(9, 2)`) |
| — | 2 | default_len | present only for a parameter with `DEFAULT` |
| — | variable | default | the default's expression as written, UTF-8 |

### `SqlOptions` (variable)

The `OPTIONS` entry: the `SET OPTION` values, `count` pairs of a
2-byte length and the option's name, a 2-byte length and its value as
written, UTF-8.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | count | |
| 2 | 2 | reserved | 0 |
| 4 | variable | options | |

### `SqlVariable` (variable)

The `VARIABLE` entry of a global variable's `*SRVPGM` (kind 9; the
object has no program, and is only the variable's name and authority).
The parts follow the fixed 16 bytes: `type_len` bytes of the type as SQL
writes it (`DECIMAL(9, 2)`), `default_len` bytes of the `DEFAULT`
expression as written (both UTF-8). A job's value lives in its SQL
session, made from the default the first time the job reads it.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | flags | bit 0 `CONSTANT`, bit 1 a `DEFAULT` is given |
| 1 | 1 | reserved | 0 |
| 2 | 2 | type_len | |
| 4 | 4 | default_len | |
| 8 | 8 | reserved2 | 0 |
| 16 | variable | parts | as above |

### `SqlType` (variable)

The `TYPE` entry of a user-defined type's `*SQLUDT` (kind 10): its
source type (an array type's element type) as SQL writes it,
`source_len` bytes of UTF-8 after the fixed 16.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | metatype | `T` (x'54') a distinct type, `A` (x'41') an array type |
| 1 | 1 | reserved | 0 |
| 2 | 2 | source_len | |
| 4 | 4 | reserved2 | 0 |
| 8 | 8 | cardinality | an array type's largest cardinality (2147483647 for `ARRAY[]`); 0 otherwise |
| 16 | variable | parts | the source type |

### `SqlColType` (variable)

The `COLTYPE` entry of a table or view (kinds 1, 2, 11): one per column
of a distinct type, linking the field to the type's `*SQLUDT`. The
field keeps the source type; the entry makes the column the type's
(`SYSCOLUMNS.DATA_TYPE` `DISTINCT`, strong typing, `DROP TYPE`'s
`SQL0478`).

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | field | the field's system name, CP037 |
| 10 | 2 | reserved | 0 |
| 12 | 16 | type | `ObjectId` of the type's `*SQLUDT` |
| 28 | 10 | library | the type's library, CP037 |
| 38 | 2 | name_len | |
| 40 | 8 | reserved2 | 0 |
| 48 | variable | name | the type's SQL name, UTF-8 |

### `SqlColStats` (variable)

The `COLSTATS` entry of a physical file (kinds 1 and 11; a file made
by DDS gets a kind 1 `*SQLINF` for it, as for constraints): one per
member and column whose statistics were collected (`QSYS2.SYSCOLUMNSTAT`,
the collection job `QDBFSTCCOL`), so they outlive an IPL. The planner
reads a file's entries the first time it weighs the file. `column` is
the column's SQL name (UTF-8); `bounds` are `bound_count`
`SqlStatValue`s, the upper bounds of the histogram's equal-depth ranges
in ascending order; `frequent` are `frequent_count` pairs of an 8-byte
little-endian IEEE double (the value's share of the rows) and an
`SqlStatValue`.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 16 | member | `ObjectId` of the `*MBR` |
| 16 | 10 | field | the column's system name, CP037 |
| 26 | 2 | column_len | |
| 28 | 2 | bound_count | |
| 30 | 2 | frequent_count | |
| 32 | 8 | distinct | distinct non-null values |
| 40 | 8 | nulls | null values |
| 48 | 4 | avg_len | average length of the values' text |
| 52 | 4 | max_len | longest |
| 56 | 8 | rows | the member's records when collected |
| 64 | 8 | deleted | its deleted records then |
| 72 | 8 | slots | its slots then |
| 80 | 8 | created | Unix seconds, first collected |
| 88 | 8 | updated | Unix seconds, last collected |
| 96 | variable | column | then `bounds`, then `frequent` |

### `SqlStatValue` (variable)

One value of a `COLSTATS` entry. `kind`: 0 null (no bytes), 1 a number
(decimal text, `-12.50`), 2 a character string (UTF-8), 3 `DOUBLE` (8
bytes, little-endian IEEE), 4 `REAL` (4 bytes), 5 `DECFLOAT` (text,
read as `DECFLOAT(34)`), 6 a date (a 2-byte little-endian year, the
month, the day), 7 a time (hour, minute, second), 8 a timestamp (the
date's 4 bytes, the time's 3, the precision, then the picoseconds as an
8-byte little-endian integer), 9 a binary string (its bytes), 10
`BOOLEAN` (1 byte, 0 or 1).

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | kind | above |
| 1 | 3 | reserved | 0 |
| 4 | 4 | len | bytes that follow |
| 8 | variable | bytes | |

### 8.2 The SQL name index

A B+tree in a library header's tree root slot 0, keyed by `SqlNameKey`
(513 bytes), valued by the system object's `ObjectId` and its 10-byte
CP037 name. Schemas' SQL names are in QSYS's index.

### `SqlStatement` (variable)

The `STATEMENT` entry of a program made with embedded SQL (kind 13,
owned by the `*PGM` or `*SRVPGM`; `CRTSQLRPGI` writes it): one per
statement, in source order, as `PRTSQLINF` prints it. The program's
`OPTIONS` entry holds the precompile options, keyword and value.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | line | the statement's first source line |
| 4 | 1 | kind | 0 planned (a query or change), 1 plain, 2 a cursor's declaration |
| 5 | 3 | reserved | 0 |
| 8 | variable | text | tokens apart, host variables `:H`, UTF-8 |

### `SqlNameKey` (513 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 1 | space | 1 tables, views, aliases; 2 indexes; 3 routine specific names; 4 sequences; 5 global variables; 6 types; 7 triggers; 8 constraints; 9 schemas |
| 1 | 512 | name | UTF-8, zero padded |

### 8.3 The trigger buffer

Not stored: what a trigger program gets as its first parameter, the
buffer's length (`BINARY(4)`, big-endian) its second. IBM's layout, byte
for byte as the primary builds it
(`tools/conformance/sql/oracle/trigger/primary-facts.md`). Integers are
big-endian, characters CP037.

### `TriggerBuffer` (96 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 10 | file | the physical file |
| 10 | 10 | library | |
| 20 | 10 | member | |
| 30 | 1 | event | `1` insert, `2` delete, `3` update, `4` read |
| 31 | 1 | time | `1` after, `2` before |
| 32 | 1 | commit_level | `0` none, `1` `*CHG`, `2` `*CS`, `3` `*ALL` |
| 33 | 3 | reserved | 0 |
| 36 | 4 | ccsid | 37 |
| 40 | 4 | rrn | the record's number; 0 for a before insert |
| 44 | 4 | reserved2 | 0 |
| 48 | 4 | old_offset | 96 |
| 52 | 4 | old_len | the record length |
| 56 | 4 | old_null_offset | `old_offset + old_len` |
| 60 | 4 | old_null_len | the number of fields |
| 64 | 4 | new_offset | the old null map's end rounded up to 16, plus 16 |
| 68 | 4 | new_len | the record length |
| 72 | 4 | new_null_offset | `new_offset + new_len` |
| 76 | 4 | new_null_len | the number of fields |
| 80 | 16 | reserved3 | 0 |

The buffer ends at the new null map's end rounded up to 16, plus 16.
Every offset is set for every event; an image the event has not (the old
record of an insert, the new one of a delete or read) and all padding are
x'40'. A null map has one byte per field, `0` or `1`, whether or not the
field is null-capable.

## 9. SQL packages

A `*SQLPKG` (type 0x001E) keeps statements prepared for a client so a
later connection can run them without preparing them again: the
database host server's extended dynamic packages (JDBC
`extended dynamic=true`, ODBC) and the packages a DRDA requester binds
(`BGNBND`, `BNDSQLSTT`, `ENDBND`). The attribute area holds a
`SqlPkgAttr`; the byte space holds `stmt_count` `SqlPkgStmt` entries one
after another, `space_len` bytes in all. A package is replaced whole
when it changes (one transaction). Text is UTF-8.

### `SqlPkgAttr` (64 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | version | 1 |
| 2 | 1 | kind | 0 extended dynamic (host server), 1 bound by a DRDA requester |
| 3 | 1 | naming | 0 `*SYS`, 1 `*SQL` |
| 4 | 1 | commit | 0 `*NONE`, 1 `*CHG`, 2 `*CS`, 3 `*ALL`, 4 `*RR` |
| 5 | 1 | date_format | the host server's date format code (0 `*JUL`, 1 `*MDY`, 2 `*DMY`, 3 `*YMD`, 4 `*USA`, 5 `*ISO`, 6 `*EUR`, 7 `*JIS`) |
| 6 | 1 | date_sep | the separator character (ASCII) |
| 7 | 1 | time_format | 0 `*HMS`, 1 `*USA`, 2 `*ISO`, 3 `*EUR`, 4 `*JIS` |
| 8 | 1 | time_sep | the separator character (ASCII) |
| 9 | 1 | decimal_point | `.` or `,` (ASCII) |
| 10 | 2 | reserved | 0 |
| 12 | 4 | stmt_count | statements in the byte space |
| 16 | 8 | space_len | bytes of statements |
| 24 | 8 | token | the consistency token: the creation time in microseconds |
| 32 | 10 | default_collection | ASCII, blank padded; blank for none |
| 42 | 22 | reserved2 | 0 |

### `SqlPkgStmt` (variable)

Followed by `text_len` bytes of statement text, `cols_len` bytes
describing its result columns and `markers_len` bytes describing its
parameter markers, each an SQLDA as IBM lays it out (16-byte header,
then 80 bytes per entry: type, length, 12 reserved bytes, two 16-byte
pointers left zero, the name's length and 30 bytes of name), empty when
there are none.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | len | bytes of the entry, parts included |
| 4 | 18 | name | the statement's name, ASCII, blank padded |
| 22 | 1 | stmt_type | the host server's statement type (1 other, 2 `SELECT`, 3 `CALL`, ...); for a DRDA section 0 |
| 23 | 1 | flags | bit 0 the statement needs the default collection |
| 24 | 2 | section | the DRDA section number; 0 for the host server |
| 26 | 2 | reserved | 0 |
| 28 | 4 | text_len | |
| 32 | 4 | cols_len | |
| 36 | 4 | markers_len | |
| 40 | 8 | reserved2 | 0 |
| 48 | variable | parts | text, columns, markers |

## Frozen at V1R1M0

Frozen: the `*FILE` attribute and alias payloads, the member and dependents tables, the format sections and level identifiers, the member attribute, record slots, LOB storage and the key encoding of access paths (`database`); the `*JRN` and `*JRNRCV` payloads and the journal entry layout (`journal`). Each payload carries its own `VERSION`.

Changes require a format version bump and a migration: a reader of the old version kept beside the new one, or a conversion run at IPL or on restore, and a row in the release notes. `tools/fmtcheck` holds the frozen definitions (`tools/fmtcheck/formats.toml`) and their hashes (`formats.lock`); `cargo test -p fmtcheck` and `build test` fail when a definition changes and its version does not.

Also frozen at V1R1M0: the `*SQLINF` attribute and entry header, every entry body of §8.1 (tags 1 to 19; tag 19 `TABLE` was added before the release, which no reader of tags 1 to 18 minds; tags 20 `TEMPORAL`, 21 `HISTORY` and 22 `CONTROL` and the `TABLE` entry's bits 1 and 2 were added after it, which a V1R1M0 reader skips or keeps without a version change), the library SQL name index key (§8.2) and the trigger buffer (§8.3) (`sql-info`); the `*SQLPKG` attribute and statement entries (§9) (`sql-package`). The object header's `sql` link and the `*SQLINF`/`*SQLUDT` types are part of the store format (`docs/STORE_FORMAT.md`), bumped once for this work (object header version 2; V1R0M0's version 1 headers read as objects with no SQL information). Each payload carries its own `VERSION`; a reader skips an entry tag it does not know.
