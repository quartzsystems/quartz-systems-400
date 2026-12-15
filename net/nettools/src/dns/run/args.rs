// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The words of a command line or a batch file's line: blanks between
//! them, single or double quotes around a word with blanks in it.

/// Split `line` into words.
#[must_use]
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                any = true;
            }
            None if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            _ => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// `+[no]word[=value]`: whether on, the word in lower case, the value.
#[must_use]
pub fn plus(opt: &str) -> (bool, String, Option<String>) {
    let (w, v) = match opt.split_once('=') {
        Some((w, v)) => (w, Some(v.to_string())),
        None => (opt, None),
    };
    let w = w.to_ascii_lowercase();
    match w.strip_prefix("no") {
        Some(rest) if !rest.is_empty() && rest != "tify" => (false, rest.to_string(), v),
        _ => (true, w, v),
    }
}

/// Whether `w` is a prefix of `full` at least `min` long (BIND takes
/// abbreviations of its `+` options).
#[must_use]
pub fn abbrev(w: &str, full: &str, min: usize) -> bool {
    w.len() >= min && full.starts_with(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting() {
        assert_eq!(
            words("dig  @10.0.0.1 'a b' +short"),
            ["dig", "@10.0.0.1", "a b", "+short"]
        );
        assert_eq!(words(""), Vec::<String>::new());
        assert_eq!(words("x ''"), ["x", ""]);
        assert_eq!(plus("nocomments"), (false, "comments".into(), None));
        assert_eq!(plus("time=3"), (true, "time".into(), Some("3".into())));
        assert_eq!(plus("nsid"), (true, "nsid".into(), None));
        assert!(abbrev("mult", "multiline", 4));
    }
}
