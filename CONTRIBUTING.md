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

## Add to the app

Most things are one entry in one list. The guides say which list, and a test or the build fails
while something is missing.

| To add | Read |
|---|---|
| A style: Home, navigation and the look of every page | [6.6.1.1](docs/akaru-next/6-interface-and-experience.md#6611-styles) |
| A phone form of a style | [8.2](docs/akaru-next/8-phones-and-tablets.md#82-styles) |
| A navigation look | [6.5.1.1](docs/akaru-next/6-interface-and-experience.md#6511-how-to-add-a-navigation-look) |
| A page, a link in the bar or a sheet | [6.13.1.1](docs/akaru-next/6-interface-and-experience.md#61311-how-to-add-a-page-a-link-or-a-sheet) |
| A setting | [6.6.15.2](docs/akaru-next/6-interface-and-experience.md#66152-how-to-add-a-setting) |
| A search filter | [6.6.8](docs/akaru-next/6-interface-and-experience.md#how-to-add-a-search-filter) |
| A layout for the video player | [6.7.2](docs/akaru-next/6-interface-and-experience.md#672-controls) |
| Words on a button or in a message | [6.4.8](docs/akaru-next/6-interface-and-experience.md#648-wording) |

Build pages from the shared parts in `akaru-ui/ui/components`. They already follow the style, the
colours, the text size and reduced motion.

Every page also appears on phones and tablets, where a finger uses it. Look at it there too, with
`--touch --size 390x844` for a phone and `--touch --size 1194x834` for a tablet, and read
[8.3](docs/akaru-next/8-phones-and-tablets.md#83-touch) for what a finger needs. The tests of
[8.6](docs/akaru-next/8-phones-and-tablets.md#86-looking-at-it-without-a-phone) open every page at
these sizes.

Keep a formatting or file move separate from a behavior change when possible.
Explain what a change fixes and how you checked it. If you change a build,
configuration, migration, or permission contract, update the corresponding docs.

## Run checks

```sh
rust-formatter --check .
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

The tests that check whether every control can be reached with the keyboard
need the names of the Slint elements. Set `SLINT_EMIT_DEBUG_INFO=1` for the
build, otherwise they skip themselves:

```sh
SLINT_EMIT_DEBUG_INFO=1 scripts/test-headless-linux.sh -p akaru-slint \
  access:: -- --test-threads=1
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
