# CPYF TOFILE(*PRINT) and the catalog view's printed descriptions

Spooled files captured on pub400 (V7R5M0) on 2026-12-01 with
`SplfCapture.java` running `script.txt`: each command ran through
`QSYS2.QCMDEXC` over JDBC, and its spooled file was copied with
`CPYSPLF CTLCHAR(*FCFC)` (the first character of each line is its forms
control), its bytes read as CCSID 37, then deleted. The two tables were
made in the account's library (written `{lib}`, nine characters on the
day) and dropped after.

| Capture | What it settles |
|---|---|
| `cpyf-char` | the `*CHAR` listing of a 14-byte record (character and packed fields): the page heading, the From file/Member/Record format block, the ruler of 100 columns, the record number at column 18 and its data at 21, the count and the end mark |
| `cpyf-hex` | `*HEX`: a zone and a digit line under each piece of a record |
| `cpyf-wide-char` | a 153-byte record in two lines (the second single spaced), a blank piece spacing the next line |
| `cpyf-wide-hex` | the same under `*HEX` (every piece double spaced) |
| `cpyf-systables` | a view (a logical file): the `MBRNBR` column, three pages of a 5098-byte record (a page breaks before line 61, the ruler repeats over records only) |
| `heading-a`, `heading-abcdefghij`, `heading-sysviews` | the file and member in the heading: `LIB/FILE  MEMBER` centered in columns 56 to 89 |
| `dspfd-systables`, `dspffd-systables`, `dspdbr-systables` | `QSYS2/SYSTABLES` described: a logical file of SQL type `VIEW`, one member, `ALWUPD(*NO)`; on IBM i it is a logical file over `QSYS/QADBXREF` with 18 SQL views depending on it |

Lines with `https://pub400.com` and the blank lines spacing to them are
pub400's page footer, not IBM's; the tests drop them. The summary line's
text is IBM's message and is not compared, only its place.

Also seen at a display on pub400 (`tn5250-driver`): `DSPPFM QSYS2/SYSTABLES`
is `CPF8056` (not a physical file); `UPDDTA SYSIBM/SYSDUMMY1` opens a read
only view in DFU's display mode.

To run again, with JTOpen's `jt400.jar` and the pub400 entries of
`tools/conformance/oracle/.env` in the environment, `QS_PUB400_LIB` the
account's library:

```
javac -d OUT -cp jt400.jar tools/conformance/oracle/cpyfprt/SplfCapture.java
java -cp OUT:jt400.jar SplfCapture DIR tools/conformance/oracle/cpyfprt/script.txt
```
