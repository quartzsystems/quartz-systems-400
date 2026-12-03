// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The compiler's message texts, by identifier: Quartz's wording for
//! IBM's identifiers. `&1` takes the diagnostic's first value.

use rpgfront::Diag;

/// The texts.
const TEXTS: &[(&str, &str)] = &[
    (
        "RNF7542",
        "The argument for parameter &1 is passed by reference and must be a variable.",
    ),
    (
        "RNF3481",
        "The initial value has more decimal places than the field; the extra digits are dropped.",
    ),
    (
        "RNF0752",
        "&1 is a table: it takes no index, and the index is ignored.",
    ),
    (
        "RNF0724",
        "A declaration follows the calculations of the main procedure; it is ignored.",
    ),
    (
        "RNF0725",
        "A declaration follows the calculations of the procedure; it is ignored.",
    ),
    (
        "RNF5006",
        "Column 9 holds neither N nor a blank; a blank is assumed.",
    ),
    (
        "RNF0609",
        "The keyword is cut off at the end of the entry; it is ignored.",
    ),
    (
        "RNF5318",
        "The subroutine's name is already the name of something else; the subroutine is ignored.",
    ),
    ("RNF5428", "&1 is allowed only inside a subroutine."),
    ("RNF7260", "&1 cannot be the factor 2 of this operation."),
    (
        "RNF0334",
        "%DECPOS needs a decimal or integer value; &1 is not one.",
    ),
    (
        "RNF0001",
        "The compiler could not generate the program: &1.",
    ),
    (
        "RNF0273",
        "Copy member &1 cannot be opened; the directive is ignored.",
    ),
    (
        "RNF0024",
        "Copy member &1 is already being copied, or copies nest too deep.",
    ),
    ("RNF0705", "A conditional group has no /ENDIF."),
    ("RNF0274", "The directive is not recognized; it is ignored."),
    ("RNF0706", "/ELSE, /ELSEIF or /ENDIF has no matching /IF."),
    ("RNF0201", "&1 is not valid here."),
    ("RNF0202", "A parenthesis is missing."),
    ("RNF0203", "The operand of &1 is not valid."),
    (
        "RNF0257",
        "The specification type is out of sequence or not valid.",
    ),
    (
        "RNF0267",
        "A character literal has no closing apostrophe; one is assumed.",
    ),
    ("RNF0280", "A continued name has no continuation."),
    ("RNF0308", "The float literal is not valid."),
    (
        "RNF0599",
        "The format &1 is not valid for this built-in function.",
    ),
    (
        "RNF0618",
        "The length, digits or format given for &1 is not valid.",
    ),
    (
        "RNF0955",
        "This item cannot be the target of an assignment.",
    ),
    (
        "RNF2318",
        "No overflow indicator given for the printer file; *INOA is used, with a skip to line 6 on overflow.",
    ),
    ("RNF3304", "The definition type is not valid; S is used."),
    ("RNF3313", "The value of keyword &1 is not valid."),
    ("RNF3349", "&1 is not a data structure."),
    ("RNF3530", "The data structure has no subfields."),
    ("RNF5012", "&1 does not match an open operation."),
    (
        "RNF5013",
        "The TAG name &1 is defined already or is a reserved word; the specification is ignored.",
    ),
    (
        "RNF5034",
        "A declaration group is not ended, or ended where none is open.",
    ),
    ("RNF5346", "Operation &1 is not allowed in free form."),
    ("RNF5347", "An assignment operator is expected."),
    ("RNF5358", "&1 is not expected here."),
    ("RNF5377", "The expression should end here."),
    ("RNF5410", "No prototype is defined for the call to &1."),
    (
        "RNF5501",
        "Free-form specifications do not take a comment area.",
    ),
    (
        "RNF5507",
        "The free-form statement has no ending semicolon.",
    ),
    (
        "RNF6011",
        "The record has no space or skip entries and no PRTCTL; it spaces one line after.",
    ),
    ("RNF7014", "The arguments of &1 are not valid."),
    (
        "RNF7021",
        "Factor 1 and factor 2 differ in type or length; the specification is ignored.",
    ),
    ("RNF7023", "The program has no way to end."),
    ("RNF7030", "&1 is not defined."),
    (
        "RNF7066",
        "Record format &1 is not named by any input or output operation.",
    ),
    (
        "RNF7078",
        "The search argument's length or type differs from the file's first key field.",
    ),
    (
        "RNF7086",
        "Records of the file are read in blocks; its INFDS changes only when a block moves.",
    ),
    (
        "RNF7089",
        "File &1 keeps its indicators in a separate area, which the program passes on each operation.",
    ),
    (
        "RNF7341",
        "The subfield is only in the target structure of the EVAL-CORR.",
    ),
    (
        "RNF7342",
        "The subfield is only in the source structure of the EVAL-CORR.",
    ),
    (
        "RNF7350",
        "&1 leaves out subfields that have no namesake in the other structure.",
    ),
    ("RNF7404", "An index or position is out of range."),
    ("RNF7419", "An expression of this type is not allowed here."),
    ("RNF7421", "The types of the operands do not match."),
    (
        "RNF7510",
        "The value &1 is too short for a complete date in its format.",
    ),
    (
        "RNF7519",
        "The value &1 is too short for a complete timestamp.",
    ),
    ("RNF7535", "The arguments do not match the prototype of &1."),
    ("RNF7536", "A parameter does not match its prototype."),
    (
        "RNF0231",
        "The length given for &1 is above the largest allowed; the largest is used.",
    ),
    (
        "RNF0256",
        "A main-procedure statement after a procedure is ignored.",
    ),
    (
        "RNF0305",
        "&1 is not a valid date in the date format in effect.",
    ),
    (
        "RNF0306",
        "&1 is not a valid time in the time format in effect.",
    ),
    ("RNF0307", "&1 is not a valid timestamp."),
    ("RNF0312", "A right parenthesis is missing."),
    (
        "RNF0316",
        "&1 needs more arguments; the built-in function is ignored.",
    ),
    ("RNF0317", "&1 has more arguments than it takes."),
    (
        "RNF0331",
        "The argument of &1 has no elements; the built-in function is ignored.",
    ),
    (
        "RNF0362",
        "The start position of &1 must be numeric; the built-in function is ignored.",
    ),
    ("RNF0503", "&1 allows at most 63 digits; 63 is used."),
    ("RNF0504", "&1 allows at most 9 digits; 9 is used."),
    (
        "RNF0512",
        "&1 has more decimal positions than digits; none are used.",
    ),
    ("RNF0533", "&1 takes 3, 5, 10 or 20 digits; 10 is used."),
    (
        "RNF0604",
        "The built-in function &1 is not known; it is ignored.",
    ),
    (
        "RNF0607",
        "The rest of the entry is skipped after the error.",
    ),
    ("RNF0612", "The date format is not valid; *ISO is used."),
    (
        "RNF0637",
        "An operand is missing; the statement is ignored.",
    ),
    ("RNF1301", "Control keyword &1 is not known; it is ignored."),
    (
        "RNF1302",
        "Control keyword &1 is given more than once; it is ignored.",
    ),
    (
        "RNF1324",
        "Control keyword &1 is not allowed when a module is created; it is ignored.",
    ),
    ("RNF1502", "The procedure has no end; one is assumed."),
    ("RNF1509", "END-PROC has no procedure to end."),
    (
        "RNF2026",
        "File &1 is declared more than once; the declaration is ignored.",
    ),
    (
        "RNF2120",
        "No external description was found for file &1; the file is ignored.",
    ),
    (
        "RNF2372",
        "The USAGE value is not allowed for the file's device.",
    ),
    ("RNF3308", "&1 is not a definition keyword; it is ignored."),
    (
        "RNF3312",
        "Keyword &1 is given more than once; it is ignored.",
    ),
    ("RNF3316", "&1 is defined more than once."),
    (
        "RNF3327",
        "The keyword cannot be combined with &1; it is ignored.",
    ),
    ("RNF3358", "&1 takes a length of 4 or 8 bytes; 8 is used."),
    ("RNF3401", "The name is not valid; blanks are used."),
    (
        "RNF3430",
        "The initial value is not of the field's type; it is ignored.",
    ),
    (
        "RNF3438",
        "&1 has no data type and no LIKE; the definition is ignored.",
    ),
    ("RNF3452", "The DIM value must be from 1 to 16773104."),
    (
        "RNF3467",
        "The OVERLAY name is not a subfield of the structure; the keyword is ignored.",
    ),
    (
        "RNF3545",
        "DIM on a data structure needs QUALIFIED; the keyword is ignored.",
    ),
    ("RNF3551", "&1 has no group to end."),
    ("RNF3556", "The group has no &1; one is assumed."),
    (
        "RNF3557",
        "The length given for &1 must be at least 1; 1 is used.",
    ),
    (
        "RNF3571",
        "The LIKE adjustment must start with + or -; it is ignored.",
    ),
    (
        "RNF3576",
        "The POS value must be a number from 1 to 16773104.",
    ),
    ("RNF3596", "&1 needs at least one digit; 1 is used."),
    (
        "RNF3599",
        "A free-form subfield gives its place in its own structure with POS, not OVERLAY.",
    ),
    (
        "RNF3764",
        "Parameter &1 of the interface differs from the prototype's.",
    ),
    (
        "RNF3768",
        "The procedure already has an interface; this one is ignored.",
    ),
    (
        "RNF3901",
        "A named constant takes no keywords; the keyword is ignored.",
    ),
    (
        "RNF3905",
        "Constant &1 has no value; the definition is ignored.",
    ),
    ("RNF5016", "ENDSR has no subroutine to end."),
    ("RNF5054", "Subroutine &1 is defined more than once."),
    ("RNF5141", "The ending operation has no group to end."),
    (
        "RNF5177",
        "The group begun here has no ending operation; one is assumed at the end.",
    ),
    (
        "RNF5178",
        "The subroutine has no ENDSR before the next BEGSR; one is assumed.",
    ),
    (
        "RNF5179",
        "A parameter cannot be an indicator, the indicator array or a table; the PARM is ignored.",
    ),
    (
        "RNF5232",
        "LEAVE and ITER are allowed only inside a loop; the statement is ignored.",
    ),
    (
        "RNF5249",
        "WHEN or OTHER is not inside an open SELECT group.",
    ),
    (
        "RNF5276",
        "File &1 is not valid for this operation; the statement is ignored.",
    ),
    (
        "RNF5295",
        "ON-ERROR is allowed only inside a MONITOR group.",
    ),
    (
        "RNF5412",
        "The procedure returns no value; the RETURN value is ignored.",
    ),
    (
        "RNF5413",
        "The procedure returns a value; RETURN needs one.",
    ),
    (
        "RNF5415",
        "Procedure &1 returns a value but has no RETURN with one.",
    ),
    ("RNF7018", "&1 is not a subroutine of this procedure."),
    ("RNF7150", "Record format &1 has fields that can be null."),
    (
        "RNF7114",
        "CLEAR or RESET of record format &1 changes no field; the program does not write the format.",
    ),
    (
        "RNF3803",
        "Field &1 is not in the external description; the subfield is ignored.",
    ),
    (
        "RNF3450",
        "The value given to &1 is not valid here; the keyword is ignored.",
    ),
    (
        "RNF2109",
        "Every record format of file &1 is ignored or in error; the file is dropped.",
    ),
    (
        "RNF2407",
        "&1 is not allowed for an externally described file; it is ignored.",
    ),
    (
        "RNF2029",
        "SLN needs a record format of the display file with SLNO(*VAR).",
    ),
    (
        "RNF3704",
        "PACKEVEN is allowed only on a packed subfield given by positions; it is dropped.",
    ),
    (
        "RNF5049",
        "The extender is not one this operation takes; it is ignored.",
    ),
    (
        "RNF1524",
        "A procedure's PGMINFO keyword has no effect when a program is created.",
    ),
    (
        "RNF1519",
        "SERIALIZE needs THREAD(*CONCURRENT) on the control specification; it is ignored.",
    ),
    (
        "RNF0565",
        "&1 cannot be used while the CCSID of graphic data is ignored (CCSID(*GRAPH:*IGNORE)).",
    ),
    (
        "RNF0587",
        "The character literal given to &1 has no shift-out and shift-in around it.",
    ),
    (
        "RNF0556",
        "The value given to &1 is not character data; the function is dropped.",
    ),
    (
        "RNF0380",
        "%THIS is allowed only in a method of a Java class.",
    ),
    (
        "RNF0369",
        "The operand of %PARMNUM must be a parameter of the procedure.",
    ),
    ("RNF0342", "&1 needs a field that can be null."),
    ("RNF0337", "&1 needs a numeric value."),
    (
        "RNF0507",
        "A table searched this way must be in ascending or descending order.",
    ),
    ("RNF0574", "&1 needs a numeric value."),
    (
        "RNF5324",
        "The operation needs a high resulting indicator; none is given, so the operation is dropped.",
    ),
    ("RNF0224", "The %XML options are not valid here: &1."),
    ("RNF0236", "The %DATA options are not valid here: &1."),
    (
        "RNF5352",
        "The %HANDLER procedure does not have the interface this operation calls.",
    ),
    (
        "RNF7099",
        "The program commits or rolls back, but no file of it is opened under commitment control.",
    ),
    (
        "RNF5152",
        "DUMP is not done: neither the (A) extender nor DEBUG(*YES) is given.",
    ),
    ("RNF7027", "&1 named by CASxx is not a subroutine."),
    (
        "RNF5094",
        "The CASxx group has no ENDCS; one is assumed after it.",
    ),
    (
        "RNF7062",
        "File &1 is opened by the program (USROPN), but no OPEN operation names it.",
    ),
    (
        "RNF1520",
        "Procedures are not allowed with DFTACTGRP(*YES).",
    ),
    (
        "RNF5378",
        "CALLB is not allowed in a program created for the default activation group (DFTACTGRP(*YES)).",
    ),
    (
        "RNF7301",
        "Subfield &1 ends past the length of its data structure.",
    ),
    (
        "RNF7416",
        "The value's type does not match the target of the assignment.",
    ),
    (
        "RNF7423",
        "A condition must be a comparison, a logical expression or an indicator.",
    ),
    (
        "RNF7591",
        "&1 is not a qualified data structure; it cannot qualify a name.",
    ),
    (
        "RNF0263",
        "A numeric entry is not right-aligned in its columns.",
    ),
    ("RNF3431", "The initial value does not fit the field."),
    ("RNF5005", "Calculations follow the subroutines."),
    (
        "RNF5508",
        "Something follows the end of the free-form statement.",
    ),
    ("RNF7031", "No reference is made to &1."),
    (
        "RNF7057",
        "Half adjust has no effect: the result has no more decimals than the target.",
    ),
    ("RNF7503", "An operand of the expression is not defined."),
    ("RNF7504", "A constant divisor is zero."),
    (
        "RNF7534",
        "A global file of a module without a main procedure is not closed for it.",
    ),
    (
        "RNF7551",
        "The intermediate result keeps fewer decimals than the target.",
    ),
    ("RNF0328", "The digits given for &1 are not valid."),
    (
        "RNF0329",
        "The decimal positions given for &1 are not valid.",
    ),
    ("RNF0336", "The argument of &1 is not valid."),
    (
        "RNF0341",
        "The argument of %ADDR has no storage; the built-in function is ignored.",
    ),
    (
        "RNF0345",
        "The first argument of &1 must be character data.",
    ),
    (
        "RNF0365",
        "The length given for &1 reaches past the end of the string.",
    ),
    (
        "RNF0371",
        "The argument of &1 must be character data; the built-in function is ignored.",
    ),
    ("RNF0381", "The first argument of &1 is not valid."),
    ("RNF0528", "&1 is not an array; the index is ignored."),
    (
        "RNF0530",
        "Index &1 is outside the array; the index is ignored.",
    ),
    ("RNF0571", "The second argument of &1 must be an array."),
    (
        "RNF0580",
        "The first argument of &1 must be a date, time or timestamp.",
    ),
    (
        "RNF0581",
        "The second argument of &1 must be a date, time or timestamp.",
    ),
    ("RNF0603", "Keyword &1 needs a parameter."),
    ("RNF0614", "The time format is not valid; *ISO is used."),
    (
        "RNF0623",
        "The qualified name is not written as a structure and one of its subfields.",
    ),
    (
        "RNF0633",
        "A right parenthesis closes nothing; it is ignored.",
    ),
    (
        "RNF0655",
        "&1 is a template and has no storage to use here.",
    ),
    ("RNF1008", "The DATEDIT value is not valid."),
    (
        "RNF1303",
        "The DECEDIT value is not valid; the keyword is ignored.",
    ),
    (
        "RNF1304",
        "NOMAIN is not allowed when a program is created; it is ignored.",
    ),
    (
        "RNF1306",
        "The COPYRIGHT value must be a character literal.",
    ),
    ("RNF1311", "The EXPROPTS value is not valid."),
    (
        "RNF1317",
        "The ACTGRP value is not valid; the keyword is ignored.",
    ),
    ("RNF1331", "The OPTION value is not valid; it is ignored."),
    ("RNF1504", "Procedure &1 is defined more than once."),
    ("RNF2007", "The record length is not valid."),
    (
        "RNF2370",
        "The USAGE value must be *INPUT, *OUTPUT, *UPDATE or *DELETE.",
    ),
    (
        "RNF2403",
        "A printer file does not take keyword &1; it is ignored.",
    ),
    (
        "RNF2416",
        "File keyword &1 is given more than once; it is ignored.",
    ),
    (
        "RNF3315",
        "Subfield &1 is already in this data structure; the definition is ignored.",
    ),
    ("RNF3322", "The keyword cannot follow &1; it is ignored."),
    (
        "RNF3323",
        "The keyword cannot be combined with BASED; it is ignored.",
    ),
    (
        "RNF3333",
        "The keyword cannot be combined with OCCURS; it is ignored.",
    ),
    (
        "RNF3402",
        "The length entry is not a number; it is taken as blank.",
    ),
    ("RNF3415", "Fractional seconds must be from 0 to 12."),
    (
        "RNF3422",
        "CTDATA needs an array or table; the keyword is ignored.",
    ),
    ("RNF3459", "LIKE cannot name the definition itself."),
    (
        "RNF3504",
        "INZ(*LIKEDS) needs LIKEDS on the same data structure.",
    ),
    (
        "RNF3511",
        "A program status structure is already defined; this one is an ordinary structure.",
    ),
    (
        "RNF3520",
        "The OCCURS value must be at least 1; the keyword is ignored.",
    ),
    (
        "RNF3523",
        "No external description &1 was found for the data structure.",
    ),
    (
        "RNF3558",
        "Keyword &1 is for fixed-form definitions only; it is ignored.",
    ),
    (
        "RNF3559",
        "The length given for &1 must be at least 1; 1 is used.",
    ),
    ("RNF3561", "The prefix size of &1 must be 2 or 4."),
    (
        "RNF3564",
        "The length given for &1 must be at least 1; 1 is used.",
    ),
    ("RNF3568", "The POINTER value must be *PROC."),
    (
        "RNF3575",
        "The keyword cannot be combined with POS; it is ignored.",
    ),
    (
        "RNF3588",
        "The keyword cannot follow keyword &1; it is ignored.",
    ),
    (
        "RNF3601",
        "A standalone field does not take keyword &1; it is ignored.",
    ),
    ("RNF3716", "The to-position is before the from-position."),
    (
        "RNF3740",
        "The keyword cannot be combined with VALUE; it is ignored.",
    ),
    (
        "RNF3744",
        "The OPTIONS value is not valid; the rest is skipped.",
    ),
    (
        "RNF3753",
        "A VALUE parameter cannot take this OPTIONS value.",
    ),
    (
        "RNF3756",
        "Parameter &1 follows an optional one, so it needs OPTIONS(*NOPASS) too.",
    ),
    (
        "RNF3757",
        "Keyword &1 is not allowed for definitions in a procedure; it is ignored.",
    ),
    (
        "RNF3760",
        "Keyword &1 is not allowed for global definitions; it is ignored.",
    ),
    (
        "RNF3813",
        "The parameter of &1 must be a character literal or *DCLCASE.",
    ),
    (
        "RNF5014",
        "Operation code &1 is not valid; the specification is ignored.",
    ),
    ("RNF5023", "The operation needs a factor 2."),
    ("RNF5030", "The operation needs a result field."),
    (
        "RNF5044",
        "The decimal positions entry must be blank or 0 to 63; it is taken as 0.",
    ),
    (
        "RNF5048",
        "The operation extender is not valid; it is ignored.",
    ),
    (
        "RNF5051",
        "The resulting indicator is not valid; it is taken as blank.",
    ),
    ("RNF5053", "The operation needs a resulting indicator."),
    (
        "RNF5056",
        "TEST of a date, time or timestamp needs (E) or an error indicator.",
    ),
    ("RNF5116", "The ENDSR return point is not valid."),
    ("RNF5159", "&1 is not an array."),
    (
        "RNF5191",
        "Writing program-described file &1 needs a data structure.",
    ),
    ("RNF5202", "The operation is not allowed for file &1."),
    (
        "RNF5250",
        "OTHER is not inside a SELECT group, or follows another OTHER.",
    ),
    ("RNF5294", "The ON-ERROR status code is not valid."),
    ("RNF5296", "The MONITOR group has no ON-ERROR."),
    ("RNF5343", "An array is used where one element is needed."),
    ("RNF5344", "The operation needs an expression."),
    (
        "RNF5403",
        "&1 returns no value, so it cannot be called in an expression.",
    ),
    (
        "RNF5418",
        "A module with MAIN or NOMAIN has no main-procedure calculations; the statement is ignored.",
    ),
    ("RNF6029", "The edit word is not valid."),
    (
        "RNF7261",
        "The result field is not valid for the operation.",
    ),
    (
        "RNF7451",
        "The name &1 refers to is not defined; the built-in function is ignored.",
    ),
    ("RNF7567", "The FOR start value is not valid."),
    (
        "RNF0272",
        "The /COPY or /INCLUDE directive names no member; it is ignored.",
    ),
    (
        "RNF0289",
        "Part of the entry is not valid and is dropped; the rest is used.",
    ),
    (
        "RNF0301",
        "A hexadecimal literal has no closing apostrophe; one is assumed.",
    ),
    (
        "RNF0364",
        "The start position given to &1 lies past the end of the string; the built-in function is ignored.",
    ),
    (
        "RNF0386",
        "The first argument of &1 cannot be converted to characters.",
    ),
    (
        "RNF0510",
        "The length given for &1 here differs from its definition; the definition is used.",
    ),
    ("RNF0579", "The argument of &1 must be a number of units."),
    (
        "RNF0592",
        "&1 needs an array declared with ASCEND or DESCEND.",
    ),
    ("RNF0701", "The condition of the directive is not valid."),
    ("RNF0702", "/DEFINE and /UNDEFINE need a condition name."),
    (
        "RNF1506",
        "Keyword &1 is given more than once for the procedure; the repeat is ignored.",
    ),
    (
        "RNF2003",
        "The file type must be I, O, U or C; O is used when the designation is blank, I otherwise.",
    ),
    ("RNF2006", "The file format must be F or E; F is used."),
    (
        "RNF2013",
        "The device is not one the compiler knows; DISK is used.",
    ),
    (
        "RNF2016",
        "Column 43 of a file specification must be blank.",
    ),
    (
        "RNF2023",
        "File keyword &1 is not recognized; it is ignored.",
    ),
    (
        "RNF2079",
        "The file designation is not valid; blank is used.",
    ),
    (
        "RNF3302",
        "The data type entry is not valid; it is taken as blank.",
    ),
    (
        "RNF3703",
        "A subfield or parameter appears outside any structure, prototype or interface.",
    ),
    (
        "RNF3713",
        "The to-position lies past the end of the data structure; the from-position is used.",
    ),
    (
        "RNF3746",
        "The procedure name given to EXTPROC is not valid; the keyword is ignored.",
    ),
    (
        "RNF3747",
        "The program name given to EXTPGM is not valid; it is ignored.",
    ),
    (
        "RNF3767",
        "The interface's name &1 is not the name of its procedure.",
    ),
    (
        "RNF3776",
        "The main procedure's interface names program &1, not the program being created.",
    ),
    (
        "RNF3788",
        "Prototype &1 has no EXTPGM, so it needs DFTACTGRP(*NO).",
    ),
    (
        "RNF4036",
        "The input field ends past the file's record length; it is ignored.",
    ),
    (
        "RNF5002",
        "A calculation without a control level follows total calculations; the previous level is used.",
    ),
    (
        "RNF5007",
        "The conditioning indicator entry is not valid; it is taken as blank.",
    ),
    ("RNF5009", "The operation needs a factor 1."),
    (
        "RNF5010",
        "The operation does not take a factor 1; it is ignored.",
    ),
    (
        "RNF5039",
        "DIV cannot have a factor 2 of zero; the specification is ignored.",
    ),
    (
        "RNF5123",
        "LOOKUP's factor 2 &1 is not an array or table; the specification is ignored.",
    ),
    (
        "RNF5184",
        "An indicator result takes only '0' or '1' from factor 2.",
    ),
    (
        "RNF5215",
        "SUBST's length reaches past the end of factor 2; the specification is ignored.",
    ),
    (
        "RNF5216",
        "SUBST's start position lies past the end of factor 2; the specification is ignored.",
    ),
    (
        "RNF5248",
        "The ENDyy does not match the open group; an END is assumed.",
    ),
    (
        "RNF5270",
        "This indicator cannot be set as a resulting indicator; it is ignored.",
    ),
    (
        "RNF5425",
        "*INZSR belongs to the main procedure, not a subprocedure.",
    ),
    (
        "RNF6003",
        "The output indicator entry is not valid; it is taken as blank.",
    ),
    (
        "RNF6005",
        "The output record type must be H, D, T or E; D is used.",
    ),
    (
        "RNF6028",
        "The output data format is not valid; it is taken as blank.",
    ),
    (
        "RNF6030",
        "The output constant is not valid; the field is ignored.",
    ),
    (
        "RNF7017",
        "A structure and its own subfield overlap, which the operation does not allow; the specification is ignored.",
    ),
    (
        "RNF7043",
        "&1 is not a label, so GOTO or CABxx cannot branch to it; the specification is ignored.",
    ),
    (
        "RNF7044",
        "The result field &1 must be numeric; the specification is ignored.",
    ),
    ("RNF7056", "The result field of TIME is not one it can set."),
    (
        "RNF7262",
        "The arrays MOVEA moves between differ in type or length; the specification is ignored.",
    ),
    (
        "RNF7565",
        "EVALR needs a fixed-length character or graphic target; &1 is varying.",
    ),
    (
        "RNF7585",
        "Years, months or days cannot be added to or taken from a time.",
    ),
    ("RNF7602", "No EXCEPT operation names the output name &1."),
    (
        "RNF3818",
        "The CCSID given for &1 is not valid; the keyword is ignored.",
    ),
    (
        "RNF3585",
        "The keyword cannot follow type keyword &1; it is ignored.",
    ),
    (
        "RNF0566",
        "Graphic data takes no CCSID keyword while CCSID(*GRAPH:*IGNORE) is in effect.",
    ),
    ("RNF1013", "The first parameter of CCSID is not valid."),
    ("RNF1014", "The second parameter of CCSID is not valid."),
    ("RNF1356", "/SET and /RESTORE do not take this keyword."),
    ("RNF5269", "CAT has no number of blanks for either factor."),
    (
        "RNF5430",
        "The operation cannot take character data of another CCSID.",
    ),
    (
        "RNF3242",
        "&1 in OVERLOAD must name a procedure or a prototype that is not itself overloaded.",
    ),
    (
        "RNF3243",
        "A prototype with OVERLOAD takes no keyword but its return type; the keyword is ignored.",
    ),
    (
        "RNF3245",
        "None of the prototypes OVERLOAD lists for &1 accepts these arguments.",
    ),
    (
        "RNF3246",
        "More than one prototype OVERLOAD lists for &1 accepts these arguments; the first is used.",
    ),
    (
        "RNF3247",
        "OVERLOAD cannot name the prototype it is on; the name is ignored.",
    ),
    (
        "RNF5409",
        "The procedure's return value is dropped by the CALLP.",
    ),
    (
        "RNF3250",
        "Argument &1 does not fit the OPTIONS(*EXACT) parameter without change.",
    ),
    (
        "RNF7354",
        "Argument &1 must be a null-capable field of exactly the parameter's type for OPTIONS(*NULLIND).",
    ),
    (
        "RNF7356",
        "Argument &1 is null-capable, but the parameter is not OPTIONS(*NULLIND); its null indicator is not passed.",
    ),
    (
        "RNF3380",
        "OPTIONS(*NULLIND) needs ALWNULL(*USRCTL); the option is ignored.",
    ),
    ("RNF3201", "NULLIND needs ALWNULL(*USRCTL)."),
    (
        "RNF0516",
        "The name is already defined; the definition is ignored.",
    ),
    ("RNF7418", "The target of the assignment cannot be changed."),
    (
        "RNF0748",
        "The operand of %LIST is not valid; the function is ignored.",
    ),
    (
        "RNF1528",
        "An exported procedure has no prototype, which REQPREXP(*REQUIRE) requires.",
    ),
    ("RNF1529", "An exported procedure has no prototype."),
    (
        "RNF0344",
        "The maximum length &1 given to %STR is not valid; 1 is used.",
    ),
    (
        "RNF0359",
        "%STR needs a maximum length when it is the target of an assignment.",
    ),
    (
        "RNF0538",
        "The first argument &1 of %TIMESTAMP is not valid.",
    ),
    (
        "RNF0539",
        "The second argument &1 of %TIMESTAMP is not valid.",
    ),
    ("RNF0617", "This date format cannot be given to DATFMT."),
    ("RNF0746", "%TIMESTAMP(*UNIQUE) takes no second argument."),
    (
        "RNF5287",
        "The result field is longer than the format it is tested against.",
    ),
];

/// The text of a diagnostic, its values filled in.
#[must_use]
pub fn text(d: &Diag) -> String {
    let t = TEXTS
        .iter()
        .find(|(id, _)| *id == d.msgid)
        .map_or("Diagnostic &1.", |(_, t)| *t);
    let mut s = t.to_string();
    for (i, a) in d.args.iter().enumerate().rev() {
        s = s.replace(&format!("&{}", i + 1), a);
    }
    s.replace("&1", "").replace("  ", " ")
}

/// The text of an identifier for the message summary (no values).
#[must_use]
pub fn summary_text(id: &str) -> String {
    TEXTS.iter().find(|(i, _)| *i == id).map_or_else(
        || "Diagnostic.".to_string(),
        |(_, t)| t.replace("&1 ", "").replace("&1", "the item"),
    )
}

/// Every identifier with its text (`&1` unfilled), for the check that
/// `QRPGLEMSG` says the same (`runtime/msgf/tests/rpg_texts.rs`).
#[must_use]
pub fn texts() -> &'static [(&'static str, &'static str)] {
    TEXTS
}
