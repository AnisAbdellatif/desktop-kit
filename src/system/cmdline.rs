//! argv to a Windows command line, quoted so CommandLineToArgvW / the MSVC runtime split it back.

fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// The command line for `argv`, each argument quoted as needed.
pub fn join(argv: &[String]) -> String {
    argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(a: &[&str]) -> String {
        join(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn plain_arguments_stay_bare() {
        assert_eq!(q(&["cmd.exe", "/c", "dir"]), "cmd.exe /c dir");
        assert_eq!(q(&[r"C:\a\b.exe", r"x\y"]), r"C:\a\b.exe x\y");
    }

    #[test]
    fn spaces_quotes_and_empty_are_quoted() {
        assert_eq!(q(&["a b"]), r#""a b""#);
        assert_eq!(q(&[""]), r#""""#);
        assert_eq!(q(&[r#"say "hi""#]), r#""say \"hi\"""#);
    }

    #[test]
    fn backslashes_double_before_quotes_and_at_the_end() {
        assert_eq!(q(&[r"C:\Program Files\"]), r#""C:\Program Files\\""#);
        assert_eq!(q(&[r#"a\"b"#]), r#""a\\\"b""#);
        assert_eq!(q(&[r"a b\\"]), r#""a b\\\\""#);
        assert_eq!(q(&[r"a\b c"]), r#""a\b c""#);
    }
}
