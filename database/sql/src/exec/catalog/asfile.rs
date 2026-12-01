// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A computed view as a file: its rows, read as the context's user, put
//! in a physical file of its columns, for the commands that read files
//! (`CPYF`). The record format is the one the view would have as a file.

use db::file::{self, CreateFileOpts, MemberOpt};
use db::member::Member;
use qsname::Name;
use store::obj::ObjectId;
use store::txn::Txn;

use super::super::{SqlContext, dml, names, table};
use crate::ast::ObjectName;
use crate::error::{Result, SqlError};

/// Make file `name` in `library`, its one member and its record format
/// named `member`, holding the rows of computed view `view`; `None` when
/// `view` names none.
pub fn materialize(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    view: &ObjectName,
    (library, name, member): (ObjectId, Name, Name),
) -> Result<Option<ObjectId>> {
    if !super::is_view(view) {
        return Ok(None);
    }
    let Some((schema, rows)) = super::virtual_table(txn, ctx, view, "")? else {
        return Ok(None);
    };
    let shown: Vec<usize> = (0..schema.cols.len())
        .filter(|&i| !schema.cols[i].hidden)
        .collect();
    let cols: Vec<_> = shown.iter().map(|&i| schema.cols[i].clone()).collect();
    let mut fields = table::fields_of(&[], &cols)?;
    for f in &mut fields {
        f.identity = None;
        f.usage = None;
        f.reference = None;
        f.line = 0;
    }
    let mut rf = dds::RecordFormat::new(names::format_name(member));
    rf.fields = fields;
    rf.lay_out();
    let def = dds::PfDefinition {
        format: rf,
        unique: None,
        dup_order: None,
        reference: None,
        refaccpth: None,
        altseq: None,
        ccsid: None,
        text: None,
    };
    let id = file::create_pf(
        txn,
        library,
        name,
        &def,
        &CreateFileOpts {
            now: ctx.clock(),
            member: MemberOpt::Named(member),
            size: file::Size::NOMAX,
            ..CreateFileOpts::default()
        },
    )?;
    let t = table::table_info(txn, id)?;
    let mut m = Member::open(txn, &t.desc, &t.member)?;
    for r in rows {
        if r.len() < schema.cols.len() {
            return Err(SqlError::Database {
                what: format!(
                    "{view}: a row has {} of {} columns",
                    r.len(),
                    schema.cols.len()
                ),
                msgid: None,
            });
        }
        let values: Vec<_> = shown.iter().map(|&i| Some(r[i].clone())).collect();
        let (rec, nulls) = dml::build_record(txn, &t, &values, None)?;
        m.write_new(txn, &rec, &nulls)?;
    }
    Ok(Some(id))
}
