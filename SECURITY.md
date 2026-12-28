# Security

bx writes to your home directory, decrypts your secrets and can replace its own
binary. This page says what it promises about that, what holds each promise, and
where the promises stop.

## Report a vulnerability

Report it [privately](https://github.com/getkono/bx/security/advisories/new),
never in a public issue. Don't include a real secret, key or identity.

bx has one maintainer, so reports are handled as soon as possible, with no
promised response time. Fixes go into the latest release only.

## What bx promises

| Promise | What holds it |
|---|---|
| bx installs a new bx only when you run `bx self-upgrade`. `bx upgrade` tells you about a newer one and does not install it | [`src/upgrade.rs`](src/upgrade.rs) is the only code that runs the installer |
| `bx self-upgrade` runs only the installer its release was built with | `INSTALLER_SHA256` in `src/upgrade.rs`; the test `a_changed_installer_is_never_run` |
| A download that fails its checksum is not installed, and without a tool to check it nothing is installed | [`install.sh`](install.sh) |
| A release is published only once every archive is attached and attested | [`release-plz.yml`](.github/workflows/release-plz.yml), from the first release after v0.1.7 |
| A published release cannot be changed, and its tag cannot be moved | GitHub's immutable releases, from the first release after v0.1.7 |
| `apply` does only what `plan` shows | Both decide through the same code, in [`src/plan`](src/plan) |
| An interrupted write is found and rolled back | [`src/journal`](src/journal) and [`src/recover`](src/recover) |
| An external moves only to commits that descend from the one you have. bx shows them first, and asks unless you pass `--yes` | [`src/update.rs`](src/update.rs) and [`src/plan/external.rs`](src/plan/external.rs) |
| Secrets are decrypted inside bx and written straight to a private file | [`src/secret.rs`](src/secret.rs) |
| bx contains no `unsafe` Rust of its own | `unsafe_code = "forbid"` in [`Cargo.toml`](Cargo.toml) |

Who has read that code is a separate question, answered in
[docs/AUDIT.md](docs/AUDIT.md).

## Where the promises stop

- **A compromised repository can ship a bad release.** The checksum is stored
  beside the binary, so whoever publishes a release controls both. Immutable
  releases protect the ones already published, not the next one. The pinned
  installer does not help either: it installs whatever the latest release is.
- **`bx self-upgrade` does not check attestations.** Check one yourself, as
  below, if that matters to you.
- **An attestation is about origin.** It says which workflow and commit built an
  archive, not that the code is good.
- **The first install trusts GitHub and this repository.** `curl | sh` runs what
  `master` serves at that moment.
- **The last step of an install may not be atomic.** The new binary is moved into
  place after it is verified. When the temporary directory is on another
  filesystem, that move is a copy, and stopping it midway can leave a broken
  `bx`. Run the install line again to repair it.
- **Your config repo is code.** An `[[activation]]` names a command bx runs, and
  shell content you declare runs at every shell start. Whoever can push to that
  repo can run code on your machines. Look at `bx plan` before you apply a change
  you did not make.
- **So are externals.** bx shows you which commits are new. It does not judge
  them.
- **bx runs as you.** It has no sandbox and no privileges beyond yours.

## Verify a release

Releases after v0.1.7 are attested. With the [GitHub CLI](https://cli.github.com),
after `gh auth login`:

```bash
target=x86_64-unknown-linux-musl   # or aarch64-unknown-linux-musl, x86_64-apple-darwin, aarch64-apple-darwin
gh release download --repo getkono/bx --pattern "bx-$target.tar.gz"
gh attestation verify "bx-$target.tar.gz" --repo getkono/bx \
  --signer-workflow getkono/bx/.github/workflows/release-plz.yml
tar -xzf "bx-$target.tar.gz"       # then put bx where you want it
```

v0.1.7 and earlier have checksums only.

## What bx contacts

bx has no telemetry and no networking code of its own. It reaches the network
only through these programs:

| When | What | Where |
|---|---|---|
| `bx self-upgrade`, and the end of `bx upgrade` | `curl` or `wget`, then the installer | `raw.githubusercontent.com`, `api.github.com`, and GitHub's release downloads |
| `bx sync`, `update`, `upgrade`, and `apply` when a checkout is missing a commit | your own `git` | your config repo's remote and the externals you declared |
| After the first prompt of an interactive shell, only for externals set to `check = "auto"`, and only once their interval has passed | `bx update --background`, which runs `git` | the same git remotes, never the release server |

A command you declare, such as a tool's init, may use the network itself. bx
does not restrict it.

## What bx runs

- `git`, for your config repo and externals.
- The command of each `[[activation]]`, when `apply` refreshes its cached output,
  and `zsh`, to compile that output.
- Your pager, for a plan taller than the terminal.
- For `bx doctor`, read-only questions to `bash`, `systemctl` or `launchctl`, and
  the system's account database.
- `curl` or `wget`, and `sh`, for `bx self-upgrade`.

It never runs a `[[tool]]`'s `install` command. It only prints it.
