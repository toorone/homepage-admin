# Contributing

Thanks for helping. Bug reports and pull requests are welcome; for bigger
changes please open an issue first so we can agree on the approach.

## Running the tests

You need stable Rust (with `rustfmt` and `clippy`) and Node.js. The JavaScript
tests use only Node's built-ins, so there is nothing to `npm install`.

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
for f in tests/js/*.js; do node "$f" || exit 1; done
```

CI runs these on every push and pull request (plus `--locked` on the cargo commands and `node --check assets/app.js`).

## Running it locally

```sh
cp -r tests/fixtures/user /tmp/hp-config
CONFIG_DIR=/tmp/hp-config ALLOWED_HOSTS=localhost:3001 BIND=127.0.0.1:3001 UPDATE_CHECK=false cargo run
```

Then open http://localhost:3001.

## Screenshots

The README screenshots come from `scripts/screenshots.py` (Python Playwright;
set `CHROME` if Chrome is not at `/usr/bin/google-chrome`):

```sh
cargo build --release
python3 scripts/screenshots.py . /tmp/shots
```

Then compress each PNG to 256 colours (for example with `pngquant` or Pillow's
`quantize`) and copy them to `docs/screenshots/`, keeping each under 400 KB.

## Guidelines

- Every write goes through the `Store` write path (hash check, backup, atomic
  write). Never write config files directly.
- Never log or render secret values.
- Keep unknown YAML keys and key order intact; add a round-trip test when you
  touch parsing or writing.
- Write the test first, and keep `cargo fmt` and `clippy` clean.
- Example hosts in code, tests and docs: `admin.example.lan`,
  `homepage.example.lan`, `192.168.1.x`.
- Add a line under `## [Unreleased]` in `CHANGELOG.md`.

## Releasing

Bump `version` in `Cargo.toml`, move the `Unreleased` notes into a new
`## [X.Y.Z] - YYYY-MM-DD` section of `CHANGELOG.md`, commit, then tag and push:

```sh
git tag -a vX.Y.Z -m "vX.Y.Z" && git push origin vX.Y.Z
```

The release workflow builds and pushes the multi-arch image to GHCR and creates
the GitHub release from that changelog section.
