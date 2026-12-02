# Contributing

You need Rust 1.100 and Node 24. These are the commands CI runs:

```sh
npm ci --ignore-scripts
npm run check
npm test
npm run build   # the app embeds build/, so build the frontend before Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Pull request titles follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/): `<type>(<scope>): <description>`.

Release Please opens a release pull request for each new version. v0.1.0 ships from a `v0.1.0` tag pushed by hand.

Screenshots in `docs/screenshots/` are taken by hand on demo data.
