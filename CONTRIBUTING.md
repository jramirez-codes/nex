# Contributing

Start with [ARCHITECTURE.md](ARCHITECTURE.md) for the map of the code.

## Building and testing

[`rust-toolchain.toml`](rust-toolchain.toml) pins the toolchain CI and releases use (rustup
installs it on first build); nex needs Rust 1.88 or newer. On Linux, also the development
packages CI installs:

```sh
sudo apt-get install libxkbcommon-dev libwayland-dev libgl1-mesa-dev libx11-dev \
  libxcursor-dev libxrandr-dev libxi-dev libasound2-dev fontconfig
```

The checks CI runs (`.github/workflows/ci.yml`):

```sh
cargo fmt --all --check
scripts/check-layout.sh  # no source file of 600+ lines, no folder with 12+ of them
cargo nextest run --locked --profile ci --workspace --exclude nex-ios --exclude nex-android
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p nex-host --no-default-features -- -D warnings
shellcheck install.sh bench/*.sh packaging/macos/*.sh nex-android/build-apk.sh
# nex-host ships to servers as a static binary:
cargo build --locked -p nex-host --target x86_64-unknown-linux-musl
```

CI also runs clippy on Windows, so the Windows platform layer keeps compiling.

CI also lints the nex library for `aarch64-linux-android` (needs the NDK's clang in
`CC_aarch64_linux_android`, see `ci.yml`) and `aarch64-apple-ios` (macOS with Xcode), so the
phone backends keep compiling.

CI uses [cargo-nextest](https://nexte.st) (`cargo install cargo-nextest`), which runs the test
binaries in parallel; plain `cargo test` runs the same tests locally. nextest skips doc-tests, so
if you add one, also run `cargo test --doc`. On a pull request, CI skips what the change can't
affect: nothing Rust runs for docs/site-only changes, and nex-host's tests and static build run
only when `nex-host/` (or `Cargo.toml`/`Cargo.lock`) changed. Pushes to main run everything.

`scripts/check-layout.sh` runs in the Rust build job, so on a pull request only when `src/`,
`nex-host/`, `egui-glass/` or the build's own files changed. Run it by hand when you add or grow
a file anywhere else (`nex-android/`, `nex-ios/`, `site/`, `tools/`, `bench/`, `packaging/`,
`scripts/`, `install.sh`): otherwise it first fails on main, after the merge.

## Code conventions

- **Module docs.** Every module root opens with a `//!` comment: what it is for, then how its
  files divide the work. Keep it current when you add or move a file.
- **Folders by role.** When a module outgrows one file, split it by role the way
  `file_explorer/` is (`fs/`, `input/`, `view/`, `tests/`), using `mod.rs` for the folder root.
- **Small files, small folders.** Aim for files under about 400 lines; `scripts/check-layout.sh`
  fails at 600, and at 12 source files in one folder. Split by what the code is about and give
  each piece a name that says so. The script's allowlist is for generated and vendored files.
- **Paths.** Prefer `crate::module::item` over chains of `super::`.
- **Visibility.** Inside `app/`, items shared between its submodules are `pub(in crate::app)`;
  helpers private to a folder are `pub(super)`; modules used across the crate (`ui`, `config`,
  `layout`, …) use plain `pub`.
- **OS-specific code** goes in `platform/` only.
- **Tests** sit next to the code (`#[cfg(test)] mod tests`), or in a `tests/` folder when a
  module has shared fixtures. Whole-app behavior is tested through egui in `app/tests/`.

## Releasing

1. Bump `version` under `[workspace.package]` in `Cargo.toml` (every crate
   inherits it), and move the `Unreleased` notes in [`CHANGELOG.md`](CHANGELOG.md) under the
   new version.
2. Commit, then tag and push:

   ```sh
   git tag v0.19.0 && git push origin v0.19.0
   ```

The [release workflow](.github/workflows/release.yml) builds x86_64 and aarch64 Linux binaries
(tarballs and `.deb`s) and a universal macOS build (`nex.app` zip and a tarball), and publishes a GitHub Release
with notes taken from the changelog.
