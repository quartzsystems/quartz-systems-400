// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Output specifications of program-described printer files: each
//! record whose type (`H D T E`, the `EXCEPT` name) and conditioning
//! match is built in a line buffer, field by field, right-aligned at
//! its end position (`+n` after the previous field), edited by code or
//! word, and printed with the record's space and skip entries (one
//! line after when none is given). `B` blanks a field after output.

use rpgfront::ast::{Expr, Lit, Output, OutputField};

use crate::codegen::Gen;
use crate::codegen::emit::quote;
use crate::codegen::expr::{V, Vk, Want};
use crate::diag::ids;
use crate::files::Dev;
use crate::names::mangle;
use crate::types::Ty;

/// Which records an output step prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// Heading and detail records.
    HeadingDetail,
    /// Total records.
    Total,
    /// Exception records with this name (empty: unnamed ones).
    Except(&'a str),
    /// Heading and detail records conditioned by an overflow
    /// indicator, at overflow time.
    Overflow,
}

/// Whether conditioning names an overflow indicator.
fn on_overflow(c: &rpgfront::ast::Conditioning) -> bool {
    c.iter().flatten().any(|i| {
        !i.not
            && matches!(
                i.ind.as_str(),
                "OA" | "OB" | "OC" | "OD" | "OE" | "OF" | "OG" | "OV"
            )
    })
}

impl Gen<'_> {
    /// Print the output records a step selects.
    pub fn output(&mut self, outputs: &[Output], step: Step<'_>) {
        for o in outputs {
            let hit = match step {
                Step::HeadingDetail => o.kind == "H" || o.kind == "D",
                Step::Total => o.kind == "T",
                Step::Except(n) => o.kind == "E" && o.except == n,
                Step::Overflow => (o.kind == "H" || o.kind == "D") && on_overflow(&o.cond),
            };
            if hit {
                self.output_record(o);
            }
        }
    }

    /// Overflow time: when a printer's overflow indicator is on, the
    /// heading and detail records it conditions print, and it goes off.
    pub fn overflow_output(&mut self, outputs: &[Output]) {
        let inds: Vec<String> = self.files.iter().filter_map(|f| f.oflind.clone()).collect();
        if inds.is_empty() || !outputs.iter().any(|o| on_overflow(&o.cond)) {
            return;
        }
        let any = self.b.temp("ind");
        self.b.ins(format!("store {any}, *OFF"));
        for i in &inds {
            let x = format!("${}", i.trim_start_matches('*').to_ascii_lowercase());
            let r = self.b.reg();
            self.b.ins(format!("{r} = load {x}"));
            let on = self.b.label();
            let next = self.b.label();
            self.b.term(format!("brif {r}, {on}, {next}"));
            self.b.place(&on);
            self.b.ins(format!("store {any}, *ON"));
            self.b.place(&next);
        }
        let r = self.b.reg();
        self.b.ins(format!("{r} = load {any}"));
        let go = self.b.label();
        let done = self.b.label();
        self.b.term(format!("brif {r}, {go}, {done}"));
        self.b.place(&go);
        self.in_overflow = true;
        self.output(outputs, Step::Overflow);
        self.in_overflow = false;
        for i in &inds {
            let x = format!("${}", i.trim_start_matches('*').to_ascii_lowercase());
            self.b.ins(format!("store {x}, *OFF"));
        }
        self.b.place(&done);
    }

    fn output_record(&mut self, o: &Output) {
        let Some(f) = self.files.iter().find(|f| f.name == o.name).cloned() else {
            self.err(ids::FILE_NOT_DEFINED, 30, o.name.clone());
            return;
        };
        if f.dev == Dev::Disk && !f.external {
            self.at = o.at;
            let skip = self.b.label();
            if !o.cond.is_empty() {
                let r = self.conditioning(&o.cond);
                let run = self.b.label();
                if let Some(r) = r {
                    self.b.term(format!("brif {r}, {run}, {skip}"));
                }
                self.b.place(&run);
            }
            self.disk_output(o, &f);
            self.b.place(&skip);
            return;
        }
        if f.dev != Dev::Printer || f.external {
            self.err(ids::UNSUPPORTED, 30, "output");
            return;
        }
        self.at = o.at;
        if o.space.iter().all(|s| s.trim().is_empty()) && f.prtctl.is_none() {
            self.diags
                .push(rpgfront::Diag::new(ids::SPACE_DEFAULT, 0, o.at));
        }
        let skip = self.b.label();
        if !o.cond.is_empty() {
            let r = self.conditioning(&o.cond);
            let run = self.b.label();
            if let Some(r) = r {
                self.b.term(format!("brif {r}, {run}, {skip}"));
            }
            self.b.place(&run);
        }
        // Fetch overflow: the overflow lines first when it is on.
        if o.fetch == "F" && !self.in_overflow {
            let outputs = self.outputs.clone();
            self.overflow_output(&outputs);
        }
        let len = if f.reclen == 0 { 132 } else { f.reclen };
        let line = self.b.temp(&format!("char({len})"));
        self.b.ins(format!("mov {line}, *BLANKS"));
        let mut prev_end: u32 = 0;
        for fld in &o.fields {
            if let Some(end) = self.output_field(fld, &line, len, prev_end) {
                prev_end = end;
            }
        }
        let n = |s: &str| s.trim().parse::<u16>().unwrap_or(0);
        let (sb, sa, kb, ka) = (
            n(&o.space[0]),
            n(&o.space[1]),
            n(&o.space[2]),
            n(&o.space[3]),
        );
        let sa = if o.space.iter().all(|s| s.trim().is_empty()) {
            1
        } else {
            sa
        };
        let ctl = match self.prtctl_place(&f) {
            Some(p) => self.prtctl_read(&f, &p),
            None => [sb, sa, kb, ka].map(|v| v.to_string()),
        };
        let st = self.b.reg();
        self.b.ins(format!(
            "{st} = prtio {} WRITE fmt({}) rec({line}) ctl({}, {}, {}, {})",
            mangle(&f.name),
            mangle(&f.name),
            ctl[0],
            ctl[1],
            ctl[2],
            ctl[3]
        ));
        if let Some(p) = self.prtctl_place(&f) {
            self.prtctl_line(&f, &p, &ctl);
        }
        if let Some(ind) = &f.oflind {
            let ov = self.overflow_crossed(&f.name, &st);
            let on = self.b.label();
            let cont = self.b.label();
            self.b.term(format!("brif {ov}, {on}, {cont}"));
            self.b.place(&on);
            let ind = ind.clone();
            self.oflind_on(&ind);
            self.b.place(&cont);
        }
        self.b.place(&skip);
    }

    /// One field into the line; its end position.
    fn output_field(
        &mut self,
        fld: &OutputField,
        line: &str,
        len: u32,
        prev_end: u32,
    ) -> Option<u32> {
        self.at = fld.at;
        let skip = if fld.cond.is_empty() {
            None
        } else {
            let r = self.conditioning(&fld.cond)?;
            let run = self.b.label();
            let skip = self.b.label();
            self.b.term(format!("brif {r}, {run}, {skip}"));
            self.b.place(&run);
            Some(skip)
        };
        // A whole array: every element, edited ones two blanks apart.
        if let Some(n) = self.whole_array(&fld.field) {
            let end = self.output_array(fld, line, len, prev_end, n);
            if let Some(s) = skip {
                self.b.place(&s);
            }
            return end;
        }
        // The text and its width; a field blanked after output.
        let mut blank = None;
        let (text, width): (String, u32) = if fld.field.is_empty() {
            match &fld.constant {
                Some(Expr::Lit(Lit::Char(s), _)) => {
                    (quote(s), u32::try_from(s.chars().count()).unwrap_or(0))
                }
                _ => {
                    self.err(ids::BAD_KEYWORD_VALUE, 30, "constant");
                    return None;
                }
            }
        } else {
            let name = fld.field.clone();
            let e = if name.starts_with('*') {
                Expr::Special {
                    word: name.clone(),
                    index: None,
                    at: fld.at,
                }
            } else {
                Expr::Ref {
                    name: name.clone(),
                    steps: Vec::new(),
                    at: fld.at,
                }
            };
            let v = if name == "PAGE" || name.starts_with("PAGE") && name.len() == 5 {
                self.page_field(&name)
            } else if let Some(fmt) = match name.as_str() {
                "UDATE" => Some("*MDY"),
                "*DATE" => Some("*USA"),
                _ => None,
            } {
                // The job date as a number.
                let at = fld.at;
                let date = Expr::Bif {
                    name: "%DATE".into(),
                    args: Vec::new(),
                    at,
                };
                let f = Expr::Special {
                    word: fmt.into(),
                    index: None,
                    at,
                };
                self.expr(
                    &Expr::Bif {
                        name: "%DEC".into(),
                        args: vec![date, f],
                        at,
                    },
                    Want::default(),
                )?
            } else {
                self.expr(&e, Want::default())?
            };
            let v = self.as_chars(&v);
            let edited = self.edited(&v, fld)?;
            if fld.blank {
                blank = Some(v);
            }
            edited
        };
        let end = match fld.end.trim() {
            "" => prev_end + width,
            e if e.starts_with('+') => prev_end + e[1..].trim().parse::<u32>().unwrap_or(0) + width,
            e => e.parse::<u32>().unwrap_or(prev_end + width),
        };
        if end > len || width > end {
            self.err(ids::INDEX_RANGE, 30, fld.end.clone());
            return None;
        }
        let start = end - width;
        if width > 0 {
            let p = self.b.reg();
            self.b.ins(format!("{p} = addr {line}"));
            self.b
                .ins(format!("mov [{p} +{start}]:char({width}), {text}"));
        }
        if let Some(v) = blank {
            self.blank_after(&v);
        }
        if let Some(s) = skip {
            self.b.place(&s);
        }
        Some(end)
    }

    /// The elements of an array (not a table) named alone.
    fn whole_array(&self, name: &str) -> Option<u32> {
        if name.is_empty() || name.starts_with('*') {
            return None;
        }
        let id = self.t.find(self.scope, name)?;
        let s = &self.t.syms[id];
        (s.dim > 0 && !s.table).then_some(s.dim)
    }

    /// An array's elements into the line, ending at the end position:
    /// edited elements with two blanks before each but the first.
    fn output_array(
        &mut self,
        fld: &OutputField,
        line: &str,
        len: u32,
        prev_end: u32,
        n: u32,
    ) -> Option<u32> {
        let edited_codes =
            !fld.edit.is_empty() || matches!(fld.constant, Some(Expr::Lit(Lit::Char(_), _)));
        let gap = if edited_codes { 2 } else { 0 };
        let mut pieces = Vec::new();
        for i in 1..=n {
            let e = Expr::Ref {
                name: fld.field.clone(),
                steps: vec![rpgfront::ast::Step::Args(vec![Expr::Lit(
                    Lit::Num(i.to_string()),
                    fld.at,
                )])],
                at: fld.at,
            };
            let v = self.expr(&e, Want::default())?;
            let v = self.as_chars(&v);
            pieces.push(self.edited(&v, fld)?);
        }
        let width: u32 = pieces.iter().map(|(_, w)| *w).sum::<u32>() + gap * (n - 1);
        let end = match fld.end.trim() {
            "" => prev_end + width,
            e if e.starts_with('+') => prev_end + e[1..].trim().parse::<u32>().unwrap_or(0) + width,
            e => e.parse::<u32>().unwrap_or(prev_end + width),
        };
        if end > len || width > end {
            self.err(ids::INDEX_RANGE, 30, fld.end.clone());
            return None;
        }
        let mut at = end - width;
        for (k, (text, w)) in pieces.into_iter().enumerate() {
            // The blanks between elements are printed too.
            if k > 0 && gap > 0 {
                let p = self.b.reg();
                self.b.ins(format!("{p} = addr {line}"));
                self.b
                    .ins(format!("mov [{p} +{at}]:char({gap}), {}", quote("  ")));
                at += gap;
            }
            if w > 0 {
                let p = self.b.reg();
                self.b.ins(format!("{p} = addr {line}"));
                self.b.ins(format!("mov [{p} +{at}]:char({w}), {text}"));
            }
            at += w;
        }
        Some(end)
    }

    /// A field's printed form: characters as they are; numbers by edit
    /// code, edit word, or as zoned digits.
    fn edited(&mut self, v: &V, fld: &OutputField) -> Option<(String, u32)> {
        if v.ty.is_string() {
            if v.ty.is_varying() {
                let n = v.ty.str_len().unwrap_or(0);
                let t = self.b.temp(&format!("char({n})"));
                self.b.ins(format!("mov {t}, {}", v.op));
                return Some((t, n));
            }
            return Some((v.op.clone(), v.ty.str_len().unwrap_or(0)));
        }
        if v.ty == Ty::Ind {
            let c = self.ind_as_char(v);
            return Some((c.op, 1));
        }
        if v.ty.is_datetime() {
            let n = self.t.size(&v.ty);
            return Some((v.op.clone(), n));
        }
        if !v.ty.is_numeric() {
            self.err(ids::TYPE_MISMATCH, 30, fld.field.clone());
            return None;
        }
        // An edit code with `*` or the currency symbol in the constant
        // columns: asterisk fill or a floating currency symbol.
        let fill = match (&fld.constant, fld.edit.is_empty()) {
            (Some(Expr::Lit(Lit::Char(w), _)), false) if w.chars().count() == 1 => w.chars().next(),
            _ => None,
        };
        if let Some(Expr::Lit(Lit::Char(word), _)) = &fld.constant
            && fill.is_none()
        {
            let src = self.num_place(v);
            let n = u32::try_from(word.chars().count()).unwrap_or(1).max(1);
            let t = self.b.temp(&format!("char({n})"));
            let desc = self.desc_of(&src);
            self.rt_proc(
                "_QRNX_EDITW",
                "($dst: char(1) *VARSIZE, byval $dlen: i32, $src: bytes(1) *VARSIZE, byval $desc: i64, const $word: char(1) *VARSIZE, byval $wlen: i32)",
            );
            let wl = V::lit(Ty::Char(n), quote(word));
            let w = self.lit_storage(&wl);
            self.b.ins(format!(
                "callb _QRNX_EDITW({t}, {n}, {}, {desc}, {w}, {n})",
                src.op
            ));
            return Some((t, n));
        }
        if !fld.edit.is_empty() {
            let code = fld.edit.chars().next()?;
            let src = self.num_place(v);
            let (d, s) = src.ty.shape().unwrap_or((30, 0));
            let shape = qdecimal::Shape::new(d.max(1), s).ok()?;
            let opts = qdecimal::EditOpts {
                fill: match fill {
                    Some('*') => qdecimal::Fill::Asterisk,
                    Some(c) => qdecimal::Fill::Currency(c),
                    None => qdecimal::Fill::Blank,
                },
                ..qdecimal::EditOpts::default()
            };
            let width = qdecimal::code_width(shape, code, &opts).ok()?;
            let width = u32::try_from(width).unwrap_or(0);
            let t = self.b.temp(&format!("varchar({})", width.max(1)));
            let desc = self.desc_of(&src);
            self.rt_proc(
                "_QRNX_EDITC",
                "($dst: varchar(1) *VARSIZE, $src: bytes(1) *VARSIZE, byval $desc: i64, byval $code: i32, byval $fill: i32, const $cur: char(1) *VARSIZE)",
            );
            self.b.ins(format!(
                "callb _QRNX_EDITC({t}, {}, {desc}, {}, {}, {})",
                src.op,
                u32::from(code),
                self.ctl.edit_flags()
                    | match fill {
                        Some('*') => 1,
                        Some(_) => 2,
                        None => 0,
                    },
                quote(&fill.filter(|c| *c != '*').unwrap_or(' ').to_string())
            ));
            let c = self.b.temp(&format!("char({})", width.max(1)));
            self.b.ins(format!("mov {c}, {t}"));
            return Some((c, width));
        }
        // No edit: the zoned digits, the sign in the last zone.
        let (d, s) = match &v.ty {
            Ty::Int(n) | Ty::Uns(n) => (*n, 0),
            Ty::Float(_) => (15, 0),
            t => t.shape()?,
        };
        let z = self.b.temp(&format!(
            "struct({d}) {{ all_: char({d}) @0, z: zoned({d},{s}) @0 }}"
        ));
        let opnd = self.dec_operand(v);
        self.b.ins(format!("dec.mov {z}.z, {opnd}"));
        let _ = Vk::Place;
        Some((format!("{z}.all_"), u32::from(d)))
    }

    /// `B`: blanks or zeros into a field after it is printed.
    fn blank_after(&mut self, v: &V) {
        if v.kind != Vk::Place {
            return;
        }
        let lit = if v.ty.is_numeric() {
            "*ZEROS"
        } else {
            "*BLANKS"
        };
        self.b.ins(format!("mov {}, {lit}", v.op));
    }

    /// `PAGE`, `PAGE1`..`PAGE7`: the page counter, advanced each time a
    /// record holding it prints.
    fn page_field(&mut self, name: &str) -> V {
        let place = format!("$page_{}", name.to_ascii_lowercase());
        self.pages.insert(place.clone());
        self.b.ins(format!("dec.add {place}, {place}, 1 prec(5,0)"));
        V::place(Ty::Zoned(4, 0), place)
    }
}

impl Gen<'_> {
    /// The address of a printer's `PRTCTL` structure, when it has one.
    fn prtctl_place(&mut self, f: &crate::files::File) -> Option<String> {
        let n = f.prtctl.as_ref()?;
        let id = self.t.find(self.scope, n)?;
        let place = crate::codegen::place_of(self.t, id);
        let a = self.b.reg();
        self.b.ins(format!("{a} = addr {place}"));
        Some(a)
    }

    /// The space before, space after, skip before and skip after the
    /// `PRTCTL` structure gives (positions 1-12, three digits each), as
    /// registers.
    fn prtctl_read(&mut self, _f: &crate::files::File, p: &str) -> [String; 4] {
        let mut out: [String; 4] = Default::default();
        for (k, o) in out.iter_mut().enumerate() {
            let src = V::place(Ty::Char(3), format!("[{p} +{}]:char(3)", k * 3));
            let t = self.tmp(&Ty::Int(10));
            self.char_to_num(&t, &src, false, false);
            let r = self.b.reg();
            self.b.ins(format!("{r} = cvt.i64 {}", t.op));
            *o = r;
        }
        out
    }

    /// The line count after a `PRTCTL` line, into positions 13-15: the
    /// program keeps it (`$pl_FILE`), a skip setting it and the spaces
    /// adding to it.
    fn prtctl_line(&mut self, f: &crate::files::File, p: &str, ctl: &[String; 4]) {
        let pl = format!("$pl_{}", mangle(&f.name));
        self.externs
            .entry(pl.clone())
            .or_insert_with(|| format!("static {pl}: i64 inz(1)"));
        let cur = self.b.reg();
        self.b.ins(format!("{cur} = load {pl}"));
        let has_skip = self.b.reg();
        self.b.ins(format!("{has_skip} = cmp.gt {}, 0", ctl[2]));
        let at = self.b.reg();
        self.b
            .ins(format!("{at} = select {has_skip}, {}, {cur}", ctl[2]));
        let a1 = self.b.reg();
        self.b.ins(format!("{a1} = add {at}, {}", ctl[0]));
        let a2 = self.b.reg();
        self.b.ins(format!("{a2} = add {a1}, {}", ctl[1]));
        self.b.ins(format!("store {pl}, {a2}"));
        let w = self.tmp(&Ty::Int(20));
        self.b.ins(format!("store {}, {a2}", w.op));
        self.b
            .ins(format!("dec.mov [{p} +12]:zoned(3,0), {} trunc", w.op));
    }
}
