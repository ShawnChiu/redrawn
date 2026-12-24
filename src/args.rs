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
    pub no_147: bool,
    pub no_interop: bool,
    /// Leave out the blur behind windows and the wallpaper it takes on the stage.
    pub no_glass: bool,
    /// Show windows where they are at once instead of gliding there.
    pub no_motion: bool,
    /// Draw every window as DWM does, without a look of our own.
    pub plain: bool,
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
                "--seconds" => args.seconds = Some(Duration::from_secs(number()?.into())),
                "--only-pid" => args.only_pid = Some(number()?),
                "--mark" => args.mark = true,
                "--cloak" => args.cloak = true,
                "--no-147" => args.no_147 = true,
                "--no-interop" => args.no_interop = true,
                "--no-glass" => args.no_glass = true,
                "--no-motion" => args.no_motion = true,
                "--plain" => args.plain = true,
                _ => return Err(format!("unknown argument {word}")),
            }
        }
        Ok(args)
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
            "--seconds 5 --mark --cloak --only-pid 42 --no-147 --no-interop --no-glass --no-motion --plain",
        );
        let expected = Args {
            seconds: Some(Duration::from_secs(5)),
            mark: true,
            cloak: true,
            only_pid: Some(42),
            no_147: true,
            no_interop: true,
            no_glass: true,
            no_motion: true,
            plain: true,
        };
        assert_eq!(all, Ok(expected));
        assert_eq!(parse(""), Ok(Args::default()));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for line in ["--what", "--seconds", "--seconds soon", "--only-pid -1"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
