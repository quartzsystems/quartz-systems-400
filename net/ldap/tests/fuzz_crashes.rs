// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Inputs the fuzzer once crashed on, kept so they stay fixed.

/// An attribute type that began with `#` was written as a comment line and
/// lost on the second read (CI run 46505815983).
#[test]
fn ldif_type_written_as_a_comment() {
    let data = include_bytes!("crashes/ldif-6da30c2e25b87e0a");
    ldap::fuzzing::ldif(data);
}
