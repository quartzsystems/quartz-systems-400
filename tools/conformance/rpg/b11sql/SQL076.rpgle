**FREE
//; cmd: CRTSQLRPGI OBJ({lib}/{name}) SRCFILE({lib}/QRPGLESRC) COMMIT(*NONE) OUTPUT(*PRINT)
//; call: CALL PGM({lib}/{name}) PARM('{lib}')
//; sql: CREATE TABLE {lib}.RS76T (K INT, V VARCHAR(10))
//; sql: INSERT INTO {lib}.RS76T VALUES (1, 'one'), (2, 'two'), (3, 'three')
ctl-opt dftactgrp(*no);
dcl-f QSYSPRT printer(132);
dcl-ds line len(132) end-ds;
dcl-c SQL_NUM 4;
exec sql include SQLDA;
dcl-pi *n;
  lib char(10);
end-pi;
// A procedure's result sets read through locators: ASSOCIATE, ALLOCATE,
// DESCRIBE PROCEDURE and DESCRIBE CURSOR, and the errors around them.
dcl-s r1 sqltype(result_set_locator);
dcl-s r2 sqltype(result_set_locator);
dcl-s r3 sqltype(result_set_locator);
dcl-s old int(20);
dcl-s txt varchar(600);
dcl-s k int(10);
dcl-s nm varchar(20);
dcl-s i int(10);
dcl-s est int(10) based(pe);
dcl-s pe pointer;

txt = 'ADDLIBLE ' + %trim(lib);
exec sql call qsys2.qcmdexc(:txt);
txt = 'create procedure ' + %trim(lib) + '/RS76P (in n int) '
  + 'language sql dynamic result sets 2 begin '
  + 'declare c1 cursor with return for select k, v from '
  + %trim(lib) + '/RS76T order by k; '
  + 'declare c2 cursor with return for select v from '
  + %trim(lib) + '/RS76T where k > n order by k desc; '
  + 'open c1; open c2; end';
exec sql execute immediate :txt;
show('create');
exec sql associate result set locators (:r1) with procedure RS76P;
show('as0');
exec sql call RS76P(1);
show('call');
SQLN = SQL_NUM;
exec sql describe procedure RS76P into :sqlda;
showda();
for i = 1 to 2;
  pe = %addr(SQL_VAR(i)) + 32;
  line = 'est ' + %char(i) + ' ' + %char(est > 0);
  write QSYSPRT line;
endfor;
exec sql associate result set locator (:r1) with procedure RS76P;
show('as1');
line = 'r1 ' + %char(r1 <> 0) + ' ' + where(r1);
write QSYSPRT line;
exec sql associate result set locators (:r1, :r2, :r3) with procedure RS76P;
show('as3');
line = 'r2-r1 ' + %char(r2 - r1) + ' r3 ' + %char(r3) + ' ' + where(r2);
write QSYSPRT line;
exec sql allocate c1 cursor for result set :r1;
show('al1');
SQLN = SQL_NUM;
exec sql describe cursor c1 into :sqlda;
showda();
for i = 1 to 4;
  exec sql fetch c1 into :k, :nm;
  line = 'c1 ' + %char(sqlcode) + ' ' + %char(k) + ' ' + nm;
  write QSYSPRT line;
endfor;
exec sql allocate c9 cursor for result set :r1;
show('al9');
exec sql allocate c2 cursor for result set :r2;
show('al2');
exec sql fetch c2 into :nm;
line = 'c2 ' + %char(sqlcode) + ' ' + nm;
write QSYSPRT line;
exec sql close c2;
show('cl2');
exec sql fetch c2 into :nm;
show('fe2');
exec sql allocate c3 cursor for result set :r2;
show('al3');
r3 = 999999;
exec sql allocate c4 cursor for result set :r3;
show('al4');
exec sql close c1;
show('cl1');
old = r1;
exec sql call RS76P(2);
show('call2');
exec sql associate result set locators (:r1) with procedure RS76P;
show('as4');
line = 'same ' + %char(r1 = old);
write QSYSPRT line;
exec sql allocate c5 cursor for result set :r1;
exec sql fetch c5 into :k, :nm;
line = 'c5 ' + %char(sqlcode) + ' ' + %char(k) + ' ' + nm;
write QSYSPRT line;
exec sql close c5;
exec sql associate result set locators (:r1) with procedure NOSUCHP;
show('as5');
txt = 'drop procedure ' + %trim(lib) + '/RS76P';
exec sql execute immediate :txt;
show('drop');
*inlr = *on;

// The SQLCA's code, state, warning flag and SQLERRD(1) to (3); not its
// tokens, which name the library.
dcl-proc show;
  dcl-pi *n;
    tag varchar(10) const;
  end-pi;
  line = tag + ' ' + %char(sqlcode) + ' ' + sqlstate + ' ' + sqlwarn(1) + ' '
    + %char(sqlerrd(1)) + ' ' + %char(sqlerrd(2)) + ' ' + %char(sqlerrd(3));
  write QSYSPRT line;
end-proc;

// Where a locator's bytes are in the SQLDA's entries: the entry and offset.
dcl-proc where;
  dcl-pi *n varchar(20);
    v int(20) value;
  end-pi;
  dcl-s e int(10);
  dcl-s o int(10);
  dcl-s b char(8) based(p);
  dcl-s p pointer;
  dcl-s want char(8) based(q);
  dcl-s q pointer;
  q = %addr(v);
  for e = 1 to SQL_NUM;
    for o = 0 to 72;
      p = %addr(SQL_VAR(e)) + o;
      if b = want;
        return %char(e) + '@' + %char(o);
      endif;
    endfor;
  endfor;
  return 'none';
end-proc;

// The SQLCA's code and the SQLDA: the header, then each entry without
// its data and indicator pointers (bytes 16 to 47).
dcl-proc showda;
  dcl-s i int(10);
  line = 'da ' + %char(sqlcode) + ' ' + sqlstate + ' ' + hex(%addr(SQLDA): 16);
  write QSYSPRT line;
  for i = 1 to SQLD;
    if i > SQLN;
      leave;
    endif;
    line = hex(%addr(SQL_VAR(i)): 16) + ' ' + hex(%addr(SQL_VAR(i)) + 48: 32);
    write QSYSPRT line;
  endfor;
end-proc;

// Bytes as hexadecimal.
dcl-proc hex;
  dcl-pi *n varchar(200);
    p pointer value;
    n int(10) value;
  end-pi;
  dcl-c DIG '0123456789ABCDEF';
  dcl-s c char(1) based(q);
  dcl-s q pointer;
  dcl-ds bb;
    bc char(1);
    bu uns(3) overlay(bc);
  end-ds;
  dcl-s o varchar(200);
  dcl-s i int(10);
  for i = 0 to n - 1;
    q = p + i;
    bc = c;
    o += %subst(DIG: %div(bu: 16) + 1: 1) + %subst(DIG: %rem(bu: 16) + 1: 1);
  endfor;
  return o;
end-proc;
