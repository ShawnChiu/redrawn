use redrawn_config::pipe;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    /// Exit after this time.
    pub seconds: Option<Duration>,
    /// For tests: never show the two windows, only note when it would be done. Nor stand in the way of the user's
    /// redrawn: take no hot key, no icon in the notification area and not the usual pipe.
    pub cloak: bool,
    /// The settings, if not the user's own.
    pub config: Option<PathBuf>,
    /// Use nothing that Windows does not document. Ordinal 147 and the InteropCompositor are such, and whatever else
    /// comes to use something undocumented has to go by this, too.
    pub documented_only: bool,
    /// The name under which the settings panel finds this one, if not the usual.
    pub pipe: Option<String>,
}

impl Args {
    pub fn parse(mut words: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = Self::default();
        while let Some(word) = words.next() {
            let mut number = || {
                let value = words.next().and_then(|v| v.parse::<u32>().ok());
                value.ok_or(format!("{word} needs a whole number"))
            };
            match word.as_str() {
                "--config" => {
                    let file = words.next().ok_or(format!("{word} needs a file"))?;
                    args.config = Some(file.into());
                }
                "--pipe" => {
                    let name = words.next().ok_or(format!("{word} needs a name"))?;
                    args.pipe = Some(name);
                }
                "--seconds" => args.seconds = Some(Duration::from_secs(number()?.into())),
                "--cloak" => args.cloak = true,
                "--documented-only" => args.documented_only = true,
                _ => return Err(format!("unknown argument {word}")),
            }
        }
        Ok(args)
    }

    /// What `pipe` says. One for tests has none otherwise.
    pub fn pipe_name(&self) -> Option<String> {
        let usual = || (!self.cloak).then(pipe::name);
        self.pipe.clone().or_else(usual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn reads_every_argument() {
        let all = parse("--seconds 5 --cloak --config e.toml --documented-only --pipe p");
        let expected = Args {
            seconds: Some(Duration::from_secs(5)),
            cloak: true,
            config: Some("e.toml".into()),
            documented_only: true,
            pipe: Some("p".into()),
        };
        assert_eq!(all, Ok(expected));
        assert_eq!(parse(""), Ok(Args::default()));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for line in [
            "--what",
            "--config",
            "--pipe",
            "--seconds",
            "--seconds soon",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn one_for_tests_never_has_the_usual_pipe() {
        let name = |line: &str| parse(line).unwrap().pipe_name();
        assert_eq!(name(""), Some(pipe::name()));
        assert_eq!(name("--config a.toml"), Some(pipe::name()));
        assert_eq!(name("--cloak"), None);
        assert_eq!(name("--cloak --pipe own"), Some("own".into()));
    }
}
