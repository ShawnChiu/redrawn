<!-- "Fixes #123" or "Part of #123". Leave the line out if there is no issue. -->

## Summary

<!-- What changes for someone who uses redrawn, and why. For a new or changed setting, show it in a few lines of
config.toml. -->

## Details

<!-- For a fix, what caused it. For a feature, how it behaves, also in unusual cases. For any choice that the code
doesn't explain, what else you tried and why you chose this way. -->

## Pictures

<!-- If windows look or move differently: before and after, in the same place, as pictures or a short recording. -->

## Testing

<!-- Which tests are new, and whether they fail without this change. What you tried by hand, on which build of Windows,
graphics card and screens with their scaling, and what you could not try. -->

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`
      pass on the pull request, and each commit builds
- [ ] Commit messages follow CONTRIBUTING.md
- [ ] New or changed settings are described in `docs/examples/config.toml`

## Limitations

<!-- What you know this change doesn't handle. Leave this out if there is none. -->

## Questions

<!-- Anything you would like a decision on. Leave this out if there is none. -->
