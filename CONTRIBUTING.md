# Contributing to Akaru

Akaru is a native Rust desktop application. Use [the README](README.md) to set
up the development environment and [the packaging guide](packaging/README.md)
to build a distributable package.

## Choose the right layer

- Put desktop views, navigation, and presentation code in `akaru-slint`.
- Put shared workflows and app-facing services in `akaru-app`.
- Keep provider-specific behavior in its provider crate. Use `akaru-net` for
  shared network policy rather than creating a second network client.
- Put local regression inputs in the nearest existing fixture directory. Use
  synthetic data and temporary files, never a personal profile or media server.

Keep a formatting or file move separate from a behavior change when possible.
Explain what a change fixes and how you checked it. If you change a build,
configuration, migration, or permission contract, update the corresponding docs.

## Run checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

During development, start with the narrowest affected target and keep
`Cargo.lock` unchanged unless the dependency change is intentional. For example:

```sh
cargo test --locked -p akaru-net --lib
cargo test --locked -p akaru-ext-runtime -p akaru-ext-seanime
```

On Linux, use the test wrapper to isolate desktop settings. To also deny
external network access while keeping local HTTP fixtures, use a host with
unprivileged user namespaces and `ip` available:

```sh
scripts/test-headless-linux.sh --isolate-network --offline -p akaru-slint -- --test-threads=1
```

Omit `--isolate-network` if namespaces are unavailable and only run suites
whose network requirements you have reviewed. The opt-in screenshot review
can run without live providers:

```sh
export AKARU_REVIEW_SHOTS="$(mktemp -d)"
scripts/test-headless-linux.sh --isolate-network --offline -p akaru-slint \
  screenshot::review_shots::review_ -- --ignored \
  --skip review_live_provider_search --test-threads=1
```

The screenshot directory is disposable. A headless test or screenshot
does not verify video rendering on a real desktop.
Say whether graphics, device authentication, or platform-native packaging was
actually tested. Use the [release checklist](docs/akaru-next/release-checklist.md)
before publishing a native package or AppImage.

## Report issues safely

Redact credentials, authenticated URLs, server names, and personal media before
posting logs or screenshots. See [SECURITY.md](SECURITY.md) for private handling
of security issues.
