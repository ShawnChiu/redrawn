use redrawn_config::pipe;
use redrawn_config::settings::Given;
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
    /// Leave out the blur behind windows and the wallpaper it takes on the stage.
    pub no_glass: bool,
    /// Let the windows in between through as well, not only the wallpaper, unless the settings say otherwise.
    pub no_xray: bool,
    /// Show windows where they are at once instead of gliding there.
    pub no_motion: bool,
    /// Draw every window as DWM does, without a look of our own.
    pub plain: bool,
    /// HLSL files that the pictures of program windows go through, unless the settings say otherwise, each with the
    /// program that it is for, in small letters, or for all others.
    pub shaders: Vec<(Option<String>, PathBuf)>,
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
                "--shader" => {
                    let value = words.next().ok_or(format!("{word} needs a file"))?;
                    let own = value.split_once('=').filter(|(program, _)| {
                        let program = program.to_lowercase();
                        program.ends_with(".exe") && !program.contains(['\\', '/'])
                    });
                    args.shaders.push(match own {
                        Some((program, file)) => (Some(program.to_lowercase()), file.into()),
                        None => (None, value.into()),
                    });
                }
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
                "--no-glass" => args.no_glass = true,
                "--no-xray" => args.no_xray = true,
                "--no-motion" => args.no_motion = true,
                "--plain" => args.plain = true,
                _ => return Err(format!("unknown argument {word}")),
            }
        }
        Ok(args)
    }

    /// What of it is about looks.
    pub fn given(&self) -> Given<'_> {
        Given {
            plain: self.plain,
            no_xray: self.no_xray,
            shaders: &self.shaders,
        }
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
            "--seconds 5 --mark --cloak --only-pid 42 --config e.toml --no-147 --no-interop --no-glass --no-xray --no-motion \
             --plain --pipe p --shader a=b.hlsl --shader Some.exe=c:/d.hlsl",
        );
        let expected = Args {
            seconds: Some(Duration::from_secs(5)),
            mark: true,
            cloak: true,
            only_pid: Some(42),
            config: Some("e.toml".into()),
            no_147: true,
            no_interop: true,
            no_glass: true,
            no_xray: true,
            no_motion: true,
            plain: true,
            shaders: vec![
                (None, "a=b.hlsl".into()),
                (Some("some.exe".into()), "c:/d.hlsl".into()),
            ],
            pipe: Some("p".into()),
        };
        assert_eq!(all, Ok(expected));
        assert_eq!(parse(""), Ok(Args::default()));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for line in [
            "--what",
            "--shader",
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
        assert_eq!(name("--plain --config a.toml"), Some(pipe::name()));
        for line in ["--cloak", "--only-pid 1", "--cloak --only-pid 1"] {
            assert_eq!(name(line), None);
            assert_eq!(name(&format!("{line} --pipe own")), Some("own".into()));
        }
    }
}
