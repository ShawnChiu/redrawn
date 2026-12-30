# Contributing to redrawn

Thank you for wanting to help!

## Reporting a bug

Open an issue with:

- What happened and what you expected
- The steps that make it happen
- The version or commit of redrawn, your build of Windows, your graphics card, and each screen with its resolution and
  scaling
- Your `config.toml` and any HLSL files it names

A picture or a short recording helps most.

## Suggesting a change

You don't need to write any code to suggest something. Open an issue, and say what you would like and what it is for.
If another program already does it, say how it does it there. If you would like to make it yourself, say so.

## Checks

The [README](README.md#getting-started) says how to build and run redrawn. Before you open a pull request, run:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

GitHub runs the same on every pull request. If windows look or move differently with your change, also look at them
yourself, and add pictures or a short recording to the pull request.

### Visual tests

Some more tests open windows of their own and compare what DWM makes of them pixel by pixel and frame by frame. What
they find depends on the computer, so neither you nor GitHub has to run them. They help to find what is hard to see,
such as something that flickers for a single frame. Run those that you need, by name:

```
cargo test -p redrawn --features visual --test motion
```

Their windows never show on the screen or take the focus. They need Windows 11 24H2 or later, a graphics card, and a
primary screen of 1920×1080 or more. Leave the screen on and the computer idle meanwhile. All of them together take
about 20 minutes.

To look for yourself instead, start redrawn and then `cargo run -p redrawn-scenes`. It opens windows of its own, and
you pick from a list what they do over and over, with a line on what you should see.

## Pull requests

- For a small fix, just open a pull request. For anything else, open an issue first.
- Keep each pull request to one feature or one fix.
- Split it into small commits, as the Commits section says. Put them in an order where each one needs only the ones
  before it. Every commit should build, so that `git bisect` can land on any of them. The checks have to pass on the
  pull request as a whole.
- A fix comes with a test that fails without it, wherever that does not take a real desktop. Test what redrawn
  calculates, with the time given by the test, as in [motion.rs](crates/redrawn/src/motion.rs).
- When you add or change a setting, describe it in [docs/examples/config.toml](docs/examples/config.toml).

## Commits

Messages follow [Conventional Commits](https://www.conventionalcommits.org):

```
feat: have DWM mix the colours of windows
fix: do not take the old contents of a window for new ones
```

- The types in use are `feat`, `fix`, `perf`, `refactor`, `test`, `docs` and `chore`.
- Put a `!` after the type when existing settings, options or files stop working as they did, as in
  `feat!: let only the wallpaper through windows by default`. Then say in the body what people have to change.
- Make one logical change in each commit, such as one fix or one feature, however many files it touches, so that each
  one can be read and undone on its own.

## License

redrawn is under the [GNU General Public License, version 3](LICENSE) only. By sending a contribution, you agree that it
is under the same license.
