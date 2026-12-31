use redrawn_config::pipe;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    /// Exit after this time.
    pub seconds: Option<Duration>,
    /// Outline every drawn window, to tell the stage from the real thing.
    pub mark: bool,
    /// For tests: never show the two windows, only note when it would be done. Take no hotkey.
    pub cloak: bool,
    /// Draw only this process's windows, also those it cloaked itself.
    pub only_pid: Option<u32>,
    /// The settings, if not the user's own.
    pub config: Option<PathBuf>,
    pub no_147: bool,
    pub no_interop: bool,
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
                "--only-pid" => args.only_pid = Some(number()?),
                "--mark" => args.mark = true,
                "--cloak" => args.cloak = true,
                "--no-147" => args.no_147 = true,
                "--no-interop" => args.no_interop = true,
                _ => return Err(format!("unknown argument {word}")),
            }
        }
        Ok(args)
    }

    /// Is this one for tests? It must not stand in the way of the user's, nor show anything of its own.
    pub fn is_test(&self) -> bool {
        self.cloak || self.only_pid.is_some()
    }

    /// What `pipe` says. One for tests has none otherwise.
    pub fn pipe_name(&self) -> Option<String> {
        let usual = || (!self.is_test()).then(pipe::name);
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
        let all = parse(
            "--seconds 5 --mark --cloak --only-pid 42 --config e.toml --no-147 --no-interop --pipe p",
        );
        let expected = Args {
            seconds: Some(Duration::from_secs(5)),
            mark: true,
            cloak: true,
            only_pid: Some(42),
            config: Some("e.toml".into()),
            no_147: true,
            no_interop: true,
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
            "--only-pid -1",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn one_for_tests_never_has_the_usual_pipe() {
        let name = |line: &str| parse(line).unwrap().pipe_name();
        assert_eq!(name(""), Some(pipe::name()));
        assert_eq!(name("--config a.toml"), Some(pipe::name()));
        for line in ["--cloak", "--only-pid 1", "--cloak --only-pid 1"] {
            assert_eq!(name(line), None);
            assert_eq!(name(&format!("{line} --pipe own")), Some("own".into()));
        }
    }
}
