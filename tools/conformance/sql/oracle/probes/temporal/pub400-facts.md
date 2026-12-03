# System-period temporal tables and RCAC on pub400 (V7R5M0)

Probes of 2026-12-03 in the account's own library (every object made was
dropped). `tp1` ran through SqlKit, `p2` to `p4` through `Probe.java`
(the message's first sentence and reason code kept), `p5` through
`../sqlpl/PlProbe.java` under commitment control (`*CHG`).
The primary (V7R1M0) has neither feature.

## Definition

- `GENERATED ALWAYS AS ROW BEGIN | ROW END | TRANSACTION START ID`; the
  type may be left out (`TIMESTAMP(12)`); another type SQL0683 (42842);
  row begin or end not `NOT NULL` SQL0593 (42831); `BY DEFAULT` SQL0104;
  two row begin columns SQL0372 (428C1).
- `PERIOD [FOR] SYSTEM_TIME (b, e)`: both spellings taken; `(e, b)` or a
  column that is not a row begin/end SQ20491 (428HN) reason 6; a column the
  table lacks SQL0205.
- `SYSCOLUMNS.HAS_DEFAULT`: `Q` row begin, `R` row end, `X` transaction
  start ID. A history table made `LIKE` the temporal table has plain
  columns (`N`, `N`, `Y`).
- `ALTER TABLE ... ADD COLUMN ... ADD PERIOD` in one statement works; the
  rows there take `9999-12-30-00.00.00.000000000000` and a null start ID.

## Versioning

- `ADD VERSIONING USE HISTORY TABLE h [ON DELETE ADD EXTRA ROW]` alone in
  its statement (another clause after it SQL0104).
- SQ20490 (428HM): reason 1 already temporal or history, reason 2 no
  period or no transaction start ID column.
- SQ20523 (428HX) for the history table: 1 a view (or temporal, history,
  ...), 4 a generated column (identity), 5 a period (the table itself),
  7 column count differs, 10 a column's name, type, length or null
  attribute differs; a history table in another schema that does not
  exist SQL0204 (the existence is checked first).
- `SYSTABLES.TEMPORAL_TYPE` `S`, `H`, `N`. `SYSPERIODS` and
  `SYSHISTORYTABLES` rows as `tp1.out` shows (`VERSIONING_STATUS` `E`,
  `ON_DELETE_ADD_EXTRA_ROW` `NO`/`YES`).
- `DROP VERSIONING` when not versioned SQ20525 (428HZ) reason 4; a
  `FOR SYSTEM_TIME` query after it SQ20524 reason 2.
- `DROP TABLE` of the history table SQL0156 (42809); `DROP TABLE` of the
  temporal table drops its history table too.

## Changes

- `INSERT` needs no journal. `UPDATE` or `DELETE` of a temporal table SQL7008
  (55019) reason 3 naming the history table when it is not journaled
  (also when the temporal table is journaled); under commitment control an
  `INSERT` into an unjournaled temporal table names the temporal table.
- Row end `9999-12-30-00.00.00.000000000000`. A nullable transaction
  start ID column stays null (autocommit and `*CHG` alike).
- Outside commitment control each row takes its own row begin (two rows
  of one `UPDATE` differ). Under commitment control the rows a transaction
  inserts share one row begin; a row inserted or already updated in the
  transaction makes no history row when it is updated or deleted again;
  `ROLLBACK` takes back the history rows.
- History row: the old row, row end the change's time.
  `ON DELETE ADD EXTRA ROW`: a delete writes the old row (end = the
  delete's time) and an extra row (begin = end = the delete's time); a
  period query shows the extra row not at all.
- Into the temporal table: a value for row begin SQL0798 (428C9).
- Into or over the history table: `INSERT`, `UPDATE` SQL0150 (42807);
  `DELETE` allowed.
- `TRUNCATE` SQ20525 reason 9; `ALTER TABLE h ADD COLUMN` SQ20525 reason 13,
  `ADD CONSTRAINT ... PRIMARY KEY` on h reason 11, `ADD PERIOD` on h reason 1;
  `DROP PERIOD` while versioned reason 2; `CREATE OR REPLACE TABLE` of the
  temporal table reason 21.
- `ALTER TABLE t ADD COLUMN` adds it to the history table too;
  `SET DATA TYPE` that widens follows to the history table, one that
  narrows SQL0190 (42837); `DROP COLUMN` SQL0196 (42817) reason 5;
  `DROP GENERATED` on row begin SQL0190.
- A view over `FOR SYSTEM_TIME` is read-only (SQL0150).

## Queries

- `FOR SYSTEM_TIME AS OF e`, `FROM e1 TO e2`, `BETWEEN e1 AND e2` after the
  table name, before the correlation name. `FROM a TO b` with `a > b`: no
  rows, no error.
- SQ20524 (428HY): reason 2 not a temporal table (also a history table or a
  table whose versioning was dropped), reason 3 the value is a column, a
  number (`AS OF 5`), reason 6 a period given while `CURRENT TEMPORAL
  SYSTEM_TIME` is set; `AS OF NULL` SQL0206.
- `SET CURRENT TEMPORAL SYSTEM_TIME = e | NULL`; a number SQ20524 reason 3;
  `VALUES CURRENT TEMPORAL SYSTEM_TIME` is `TIMESTAMP(12)`, a string
  `'2020-01-01'` taken as midnight. While set, a query of the temporal
  table without a period reads as of it, an `INSERT` SQ20535 (51046)
  through SqlKit (a prepared statement), taken through `Probe.java`'s
  `Statement.execute`.

## Row and column access control

- `CREATE PERMISSION`, `CREATE MASK` SQL0552 (42502) and `ALTER TABLE ...
  ACTIVATE ROW|COLUMN ACCESS CONTROL` SQL0552 for an account without
  `QIBM_DB_SECADM`: nothing more can be learnt on pub400.
- `VERIFY_GROUP_FOR_USER(SESSION_USER, 'QPGMR')` 0, `(SESSION_USER,
  SESSION_USER)` 1, three arguments taken.
- `SYSTABLES` has `CONTROL` (31) and `TEMPORAL_TYPE` (32);
  `SYSCONTROLS` and `SYSCONTROLSDEP` shapes in `p4.out`.
