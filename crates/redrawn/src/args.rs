use crate::command::Command;
use redrawn_config::pipe;
use std::path::PathBuf;
use std::time::Duration;

/// Says nothing of the options that are for tests.
const HELP: &str = r"redrawn draws every window on the desktop again, the way you like it.

Usage: redrawn [options]
       redrawn <command>

Commands, for the redrawn that runs already:
  pause                  Show windows as Windows draws them
  resume                 Draw them again after a pause
  toggle                 Pause or resume, as Ctrl+Alt+Backspace does
  quit                   End redrawn

Options:
      --config <file>    Read the settings from another file than %APPDATA%\redrawn\config.toml
      --documented-only  Use only what Windows documents. Try this if windows look wrong after an
                         update of Windows. There is no blur then, and there are fewer effects.
  -h, --help             Show this
  -V, --version          Show the version and the commit it was built from

What it has to say is also in %LOCALAPPDATA%\redrawn\redrawn.log
";
const VERSION: &str = concat!("redrawn ", env!("REDRAWN_VERSION"), "\n");

/// What is to be printed instead of running, if any of `words` asks for that. It does so wherever it stands, also
/// beside wrong ones and where another option expects its value: whoever asks for help never gets a run.
pub fn answer(words: &[String]) -> Option<&'static str> {
    words.iter().find_map(|word| match word.as_str() {
        "-h" | "--help" => Some(HELP),
        "-V" | "--version" => Some(VERSION),
        _ => None,
    })
}

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    /// What the redrawn that runs already is to do, instead of another one.
    pub command: Option<Command>,
    /// Exit after this time.
    pub seconds: Option<Duration>,
    /// For tests: never show the two windows, only note when it would be done. Nor stand in the way of the user's
    /// redrawn: not count as the one that runs, and take no hot key, no icon in the notification area and not the usual
    /// pipe.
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
                _ => match Command::of(&word) {
                    Some(command) if args.command.is_none() => args.command = Some(command),
                    Some(_) => return Err("only one command at a time".into()),
                    None => return Err(format!("unknown argument {word}")),
                },
            }
        }
        let alone = Self {
            command: args.command,
            pipe: args.pipe.clone(),
            ..Self::default()
        };
        if args.command.is_some() && args != alone {
            return Err("a command takes no options".into());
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

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(words(line).into_iter())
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
            command: None,
        };
        assert_eq!(all, Ok(expected));
        assert_eq!(parse(""), Ok(Args::default()));
    }

    #[test]
    fn a_command_stands_alone() {
        for (word, command) in [
            ("pause", Command::Pause),
            ("resume", Command::Resume),
            ("toggle", Command::Toggle),
            ("quit", Command::Quit),
        ] {
            assert_eq!(parse(word).unwrap().command, Some(command));
            assert!(HELP.contains(&format!("\n  {word} ")), "{word}");
        }
        // But for the pipe, which says to whom it goes.
        for line in ["--pipe p pause", "pause --pipe p"] {
            let args = parse(line).unwrap();
            assert_eq!(
                (args.command, args.pipe),
                (Some(Command::Pause), Some("p".into()))
            );
        }
        for line in [
            "pause quit",
            "pause pause",
            "pause --config a.toml",
            "--cloak quit",
            "Pause",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
        // Not where an option has its value.
        assert_eq!(parse("--config pause").unwrap().command, None);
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
    fn help_and_version_are_answered_wherever_they_stand() {
        let of = |line: &str| answer(&words(line));
        for (asks, wanted) in [
            ("-h", HELP),
            ("--help", HELP),
            ("-V", VERSION),
            ("--version", VERSION),
        ] {
            for line in [
                asks.to_string(),
                format!("--what {asks} more"),
                format!("--seconds soon {asks}"),
                format!("--config {asks}"),
            ] {
                assert_eq!(of(&line), Some(wanted), "{line}");
            }
        }
        // The first one counts.
        assert_eq!(of("-V -h"), Some(VERSION));
        // What follows depends on where it was built.
        assert!(VERSION.starts_with(concat!("redrawn ", env!("CARGO_PKG_VERSION"))));
        for line in ["", "--config a.toml --documented-only", "-v", "help"] {
            assert_eq!(of(line), None, "{line}");
        }
    }

    #[test]
    fn the_help_names_every_option_but_those_for_tests() {
        for public in [
            "--config <file>",
            "--documented-only",
            "-h, --help",
            "-V, --version",
        ] {
            assert!(HELP.contains(public), "{public}");
        }
        for hidden in ["--cloak", "--seconds", "--pipe"] {
            assert!(!HELP.contains(hidden), "{hidden}");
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
