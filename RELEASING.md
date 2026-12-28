# Releasing

Releases are automated. Land Conventional Commits on `master` and
[release-plz](https://release-plz.dev) does the rest.

1. A push to `master` opens or updates a **release PR** that bumps the version
   in `Cargo.toml` and writes `CHANGELOG.md` from the commit messages.
2. Merging that PR cuts a **GitHub Release** and a `v{version}` tag.
3. When the release job reports that it cut a release, the same workflow run's
   `build` job builds four targets, packaging each tarball with its `.sha256`,
   and the `upload-assets` job attaches them all to the Release:
   - `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`,
     cross-compiled with `cross` on a Linux runner;
   - `x86_64-apple-darwin` and `aarch64-apple-darwin`, built with `cargo` on a
     macOS runner, because `cross` cannot build for Darwin, and summed there
     with `shasum -a 256`. They are not notarized: a binary `curl` downloads
     is not quarantined, and the arm64 linker ad-hoc signs what it links.

   `install.sh` picks `bx-${ARCH}-unknown-linux-musl.tar.gz` on Linux and
   `bx-${ARCH}-apple-darwin.tar.gz` on macOS.

`install.sh` refuses to install without verifying the checksum, so the `.sha256`
assets are required. If `build` or `upload-assets` fails, the Release exists but
is not installable — re-run that run's failed jobs rather than publishing by
hand.

## Not on crates.io

`bx` is not published to a registry. `install.sh` fetching a static binary is
the only channel, because the machine `bx` is meant to set up does not have a
Rust toolchain on it yet. `release-plz.toml` therefore sets `publish = false`
with `git_only = true`, so versions are detected from git tags instead of the
registry.

## Release app

A GitHub App installed on this repository only opens the release PR, because CI
does not start on a PR opened with `GITHUB_TOKEN`. It has Contents and Pull
requests write. The workflow reads its client ID from the
`RELEASE_APP_CLIENT_ID` variable and its key from the `RELEASE_APP_PRIVATE_KEY`
secret; without them no release PR is opened. The release itself uses
`GITHUB_TOKEN`.
