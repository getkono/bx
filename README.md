# bx

**An idempotent, reversible dev-environment manager for Linux and macOS.**

`bx` is a single binary for Linux and macOS 13+, on x86_64 and aarch64. It
delivers your dotfiles, shell setup, secrets and plugin checkouts from one git
repo you own, and brings each machine in line with it, without touching a byte
you wrote.

> **Beta.** Commands, exit codes, `bx.toml` and bx's on-disk state are close to
> settled. Until 1.0 a breaking change can still happen, but only in a minor
> release, with a changelog entry and the steps to migrate.

## Why bx

- **Your files stay yours.** bx writes to marked regions, or to files you told
  it to own. A file you edited is reported and left alone unless you answer
  otherwise. bx never sets a variable that moves a tool's config, data or cache
  outside a root you declared.
- **You see it first, and you can undo it.** `bx plan` shows the diff `bx apply`
  would make. bx keeps the bytes it replaces, so `bx rm` can put them back, and
  it rolls back an `apply` that was interrupted.
- **Your shell stays fast.** What bx adds to shell startup has a 5 ms budget,
  [enforced by a benchmark in CI](bench/README.md).

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/getkono/bx/master/install.sh | sh
```

This puts `bx`, and `userbox` as a second name for it, in `~/.local/bin`. It
needs no toolchain. To read the script before running it, open
[`install.sh`](install.sh); to check a release yourself, see
[Verify a release](SECURITY.md#verify-a-release).

Upgrade with `bx self-upgrade`. If it says the installer has changed, run the
line above again. Choosing a version or a directory is covered in
[Installing and upgrading](docs/reference.md#installing-and-upgrading).

## Quick start

```bash
bx init     # find what is on this machine, ask what to manage, show the diff, apply it
bx plan     # what would change
bx apply    # change it
bx sync     # pull, apply, commit and push, no git knowledge needed
bx rm PATH  # stop managing a file and restore the original
```

The config repo is `~/.config/bx` unless you choose another place. It holds
ordinary files and a `bx.toml`:

```toml
[[target]]
path = "~/.config/starship.toml"
file = "home/.config/starship.toml"

[[activation]]                      # cached, so no shell start runs it again
name    = "starship"
command = ["starship", "init", "{shell}"]
phase   = "completions"
shells  = ["zsh"]

[aliases]
ll = "ls -l"
```

Edit it by hand or through commands; your comments and formatting survive both.
[`examples/starter`](examples/starter) is a small repo to
[start from](docs/reference.md#start-from-an-example).

## Trust

A tool that writes to your home directory and can replace itself deserves
suspicion. This is what bx promises:

- **It never upgrades itself on its own.** Only `bx self-upgrade` installs a new
  bx. The one background check fetches your config repo and the externals you set
  to `check = "auto"`. It never looks for a new bx.
- **It runs only the installer it knows.** Each release pins the SHA-256 of the
  installer, and `bx self-upgrade` refuses any other.
- **It verifies before it replaces.** A download that fails its checksum never
  reaches the bx you have.
- **Releases can be traced.** From the first release after v0.1.7, each archive
  carries a signed attestation of the workflow and commit that built it, and a
  published release can't be changed.
- **Other people's code moves only when you say so.** bx lists an external's new
  commits before moving to them, and never follows a branch whose history was
  rewritten.
- **You can leave.** `bx rm` restores the bytes it replaced, and your tools work
  without bx.

**What this does not cover.** The checksum comes from the same release as the
binary, so it catches a damaged download, not a compromised repository.
`bx self-upgrade` does not check the attestation, but
[you can](SECURITY.md#verify-a-release). An attestation says where a binary came
from, not that its code is good. bx has one maintainer.

[SECURITY.md](SECURITY.md) names the code behind each promise, and lists
everything bx contacts and runs.

## How bx is reviewed

Most of bx was written by coding agents. A human has audited the core parts and
the seams between them. CI runs tests, lints and advisory checks on every pull
request, and mutation testing on the code it changes.

That earlier audit left no signed record, so we don't ask you to count it. From
now on we use [countersign](https://github.com/getkono/countersign): a person
signs the exact content of each file they have read, and any later change shows
as unreviewed until it is signed again.

The audit starts with the code that writes to your home directory, handles
secrets, or installs bx. [CI publishes](docs/AUDIT.md#see-where-it-stands) what
is and isn't signed, including when the answer is "not yet". It does not block a
release today. [docs/AUDIT.md](docs/AUDIT.md) has the scope, and says when it
will.

## Does it replace your dotfiles manager?

Yes. bx delivers whole files, managed regions, symlinks, encrypted secrets and
git checkouts, and also sets up your shell. It does not install your tools.

The trade-off is that a plain dotfiles manager copies files and is done, while
the shell setup bx generates runs at every shell start. That is what the 5 ms
budget is for. [What your shell runs](docs/reference.md#what-your-shell-runs)
has the details.

## Documentation

- [Reference](docs/reference.md): every command, plan symbol, exit code and
  configuration section
- [Security](SECURITY.md): promises, limits, verifying a release, reporting a
  vulnerability
- [Audit](docs/AUDIT.md): what a person has signed, and what nobody has yet
- [Changelog](CHANGELOG.md) and [how releases are made](RELEASING.md)

## Feedback

Report a bug or request a feature, including a new architecture, distribution or
shell, through [the issue forms](https://github.com/getkono/bx/issues/new/choose).
Report a security vulnerability
[privately](SECURITY.md#report-a-vulnerability), never in a public issue.

## License

MIT
