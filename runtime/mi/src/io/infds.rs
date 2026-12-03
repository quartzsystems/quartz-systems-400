// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The file information data structure: the positions the runtime keeps
//! current, as `(offset, length)` from 0. `docs/RPG.md` has the table;
//! `tools/conformance/tests/rpg_layouts.rs` compares the two.

/// The file name.
pub const FILE: (usize, usize) = (0, 8);
/// `1` while the file is open.
pub const OPEN: (usize, usize) = (8, 1);
/// `1` at end of file.
pub const EOF: (usize, usize) = (9, 1);
/// The status code, zoned.
pub const STATUS: (usize, usize) = (10, 5);
/// The operation code: five characters and `F` or `R`.
pub const OPCODE: (usize, usize) = (15, 6);
/// The routine running.
pub const ROUTINE: (usize, usize) = (21, 8);
/// The statement number.
pub const STMT: (usize, usize) = (29, 8);
/// The record format.
pub const RECORD: (usize, usize) = (37, 8);
/// The message identifier of an error.
pub const MSGID: (usize, usize) = (45, 7);
/// The open data path's type: `DB` for a database file.
pub const ODP_TYPE: (usize, usize) = (80, 2);
/// The open feedback's file name.
pub const ODP_FILE: (usize, usize) = (82, 10);
/// The open feedback's library.
pub const ODP_LIB: (usize, usize) = (92, 10);
/// The spooled file's name: nulls for a database file.
pub const SPOOL_FILE: (usize, usize) = (102, 10);
/// The spooled file's number, binary.
pub const SPOOL_NUM: (usize, usize) = (122, 2);
/// The open feedback's record length, binary.
pub const RECLEN: (usize, usize) = (124, 2);
/// The key length, binary.
pub const KEYLEN: (usize, usize) = (126, 2);
/// The member open.
pub const MEMBER: (usize, usize) = (128, 10);
/// The file type, binary: 21 for a database file.
pub const FILE_TYPE: (usize, usize) = (146, 2);
/// The records in the member at open, binary.
pub const RECORDS: (usize, usize) = (155, 4);
/// The access type: `AR`, `KU`, `KF`.
pub const ACCESS: (usize, usize) = (159, 2);
/// `U` for unique keys, `D` for duplicates allowed.
pub const DUPKEY: (usize, usize) = (161, 1);
/// `Y` for a source file.
pub const SOURCE: (usize, usize) = (162, 1);
/// Records per block, binary.
pub const BLOCKED: (usize, usize) = (185, 2);
/// The open count, binary.
pub const OPEN_COUNT: (usize, usize) = (206, 2);
/// The based-on members open, binary.
pub const BASED_MBRS: (usize, usize) = (210, 2);
/// The devices defined, binary.
pub const NUM_DEVS: (usize, usize) = (226, 2);
/// The device name: `DATABASE`.
pub const DEV_NAME: (usize, usize) = (228, 10);
/// The I/O feedback's offset to the file's own area, binary.
pub const IO_OFFSET: (usize, usize) = (240, 2);
/// Records written, binary.
pub const WRITES: (usize, usize) = (242, 4);
/// Records read, binary.
pub const READS: (usize, usize) = (246, 4);
/// Write-read operations, binary.
pub const WRITE_READS: (usize, usize) = (250, 4);
/// Other operations, binary.
pub const OTHERS: (usize, usize) = (254, 4);
/// The current operation's code.
pub const CUR_OP: (usize, usize) = (259, 1);
/// The I/O feedback's record format.
pub const IO_FORMAT: (usize, usize) = (260, 10);
/// The last I/O's length, binary.
pub const IO_LEN: (usize, usize) = (282, 4);
/// The database feedback's size, binary.
pub const DB_SIZE: (usize, usize) = (366, 4);
/// Records the file holds locked, binary.
pub const LOCKED: (usize, usize) = (376, 2);
/// Key fields, binary.
pub const NUM_KEYS: (usize, usize) = (386, 2);
/// The database feedback's key length, binary.
pub const DB_KEYLEN: (usize, usize) = (392, 2);
/// The member's number, binary.
pub const MBR_NUM: (usize, usize) = (394, 2);
/// The relative record number, binary.
pub const RRN: (usize, usize) = (396, 4);
/// The key of the last record read, as long as the key.
pub const KEY: (usize, usize) = (400, 0);

/// Every position, by the name the table in `docs/RPG.md` gives it.
pub const FIELDS: &[(&str, (usize, usize))] = &[
    ("file", FILE),
    ("open", OPEN),
    ("eof", EOF),
    ("status", STATUS),
    ("opcode", OPCODE),
    ("routine", ROUTINE),
    ("stmt", STMT),
    ("record", RECORD),
    ("msgid", MSGID),
    ("odptype", ODP_TYPE),
    ("odpfile", ODP_FILE),
    ("odplib", ODP_LIB),
    ("splfile", SPOOL_FILE),
    ("splnum", SPOOL_NUM),
    ("reclen", RECLEN),
    ("keylen", KEYLEN),
    ("member", MEMBER),
    ("filetype", FILE_TYPE),
    ("records", RECORDS),
    ("access", ACCESS),
    ("dupkey", DUPKEY),
    ("source", SOURCE),
    ("blocked", BLOCKED),
    ("opencount", OPEN_COUNT),
    ("basedmbrs", BASED_MBRS),
    ("numdevs", NUM_DEVS),
    ("devname", DEV_NAME),
    ("iooffset", IO_OFFSET),
    ("writes", WRITES),
    ("reads", READS),
    ("writereads", WRITE_READS),
    ("others", OTHERS),
    ("curop", CUR_OP),
    ("ioformat", IO_FORMAT),
    ("iolen", IO_LEN),
    ("dbsize", DB_SIZE),
    ("locked", LOCKED),
    ("numkeys", NUM_KEYS),
    ("dbkeylen", DB_KEYLEN),
    ("mbrnum", MBR_NUM),
    ("rrn", RRN),
    ("key", KEY),
];
