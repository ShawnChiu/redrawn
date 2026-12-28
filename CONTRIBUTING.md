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
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The tests open windows of their own and compare what redrawn makes of them pixel by pixel. These windows never show on
the screen or take the focus. The tests need Windows 11 24H2 or later, and they take a while.

GitHub runs the same checks on every pull request, except for the tests of redrawn that need a real desktop with a GPU,
which GitHub's machines do not have. So please run those yourself.

## Pull requests

- For a small fix, just open a pull request. For anything else, open an issue first.
- Keep each pull request to one feature or one fix.
- Split it into small commits, as the Commits section says. Put them in an order where each one needs only the ones
  before it. Every commit should build, so that `git bisect` can land on any of them. The checks have to pass on the
  pull request as a whole.
- A change to how windows look or move comes with a test that checks it, like the ones in [crates/redrawn/tests](crates/redrawn/tests). A fix comes
  with a test that fails without it.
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
