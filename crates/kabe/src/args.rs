//! The command line.

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// Print [`HELP`] and exit.
    Help,
    /// Print the version and exit.
    Version,
}

/// The `--help` text.
pub const HELP: &str = "\
kabe: live shader wallpapers

Usage: kabe [OPTIONS]

Options:
  -h, --help         print this help
  -V, --version      print the version
";

/// Reads the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    match args.into_iter().next().as_deref() {
        None | Some("-h" | "--help") => Ok(Parsed::Help),
        Some("-V" | "--version") => Ok(Parsed::Version),
        Some(other) => Err(format!("unknown argument {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Parsed, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_argument_prints_the_help() {
        assert_eq!(parse_strs(&[]), Ok(Parsed::Help));
    }

    #[test]
    fn help_and_version_flags_are_read() {
        assert_eq!(parse_strs(&["-h"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["--help"]), Ok(Parsed::Help));
        assert_eq!(parse_strs(&["-V"]), Ok(Parsed::Version));
        assert_eq!(parse_strs(&["--version"]), Ok(Parsed::Version));
    }

    #[test]
    fn an_unknown_argument_is_an_error() {
        assert_eq!(
            parse_strs(&["--nope"]),
            Err("unknown argument --nope".to_string())
        );
    }

    #[test]
    fn help_names_every_flag() {
        for text in ["-h", "--help", "-V", "--version"] {
            assert!(HELP.contains(text), "{text}");
        }
    }
}
