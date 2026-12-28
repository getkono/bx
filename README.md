# bx

> Project Status: Alpha. Linux and macOS 13+, on x86_64 and aarch64.

`bx` is a single-binary developer-environment manager. One `bx init` and
one `bx apply` replace setting up mise, sccache, uv, git, ssh, gh, starship and
the rest one tool at a time. Your configuration lives in a git repo you own;
your machine converges to it.

It **never touches a byte you wrote**: it never deletes or rewrites config you
wrote, it takes back only what it wrote itself and can prove is still as it left
it, and it never moves another tool's config, data or cache anywhere you did
not declare. Remove `bx` and every tool you manage with it still works exactly
as before.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/getkono/bx/master/install.sh | sh
```

A single binary with no runtime dependencies — it installs onto a barebones box
with no toolchain, which is the point: `bx` is what you run *before* you have
anything else. Releases ship Linux and macOS binaries for x86_64 and aarch64,
and the installer picks the one for the machine it runs on. On Linux the binary
is statically linked against musl; on macOS it links only the system libraries
every macOS ships.

It also installs as **`userbox`**. Two-letter names are a scarce namespace with
no registry, so the long name is the one that is guaranteed to keep working:
if `bx` ever collides with something on your machine, drop the short name and
nothing else changes. (`fd` ships `fdfind` on Debian for the same reason.)

To upgrade, run `bx self-upgrade`: it runs this same installer over the
installed binary. Each release pins the installer's checksum, so if the
installer has changed since your release, `bx self-upgrade` refuses and sends
you here; reinstall with the line above. `bx self-update` is the same command.

The installer reads `BX_VERSION` for a release other than the latest (e.g.
`v1.2.3`) and `BX_INSTALL_DIR` for where to put the binary (default
`~/.local/bin`), and `sh -s -- --latest` prints the latest release's tag and
installs nothing.

## Getting started

```bash
bx init         # guided setup — first machine or fifth, same command
```

`init` finds the tools and config already on the machine, asks which of them to
manage, asks for the handful of values that are yours alone, shows you the diff,
and applies it on confirmation.

It is idempotent and resumable. Run it again at any time: it says whether it
created the config repo or found yours, asks only for values that still have no
answer, offers whatever config is still unmanaged, and ends by saying where the
machine stands. On a machine that is already set up it writes nothing unless
you pick something it offers: the only question it puts is the offer of config
you have not chosen to manage, and picking nothing is a fine answer. To change an answer you already gave,
`bx init --set NAME=VALUE`.

Esc or Ctrl-C at any question stops it there. What it had already written stays
and has already been reported, and the next `bx init` picks up from that point.
Answers you typed in a run that stopped at a later value question are not kept.

### Start from an example

[`examples/starter`](examples/starter) is a small config repo: a starship prompt
and a zsh setup declared in bx's own sections. Copy it to where `bx init`
looks, then run `init`, which keeps a repo it finds. This is instead of the
plain `bx init` above, and only for a machine with no config repo yet: the first
test stops it otherwise, because `cp` would nest the example where bx does not
read it.

```bash
config="${XDG_CONFIG_HOME:-$HOME/.config}" &&
  [ ! -e "$config/bx" ] &&
  src="$(mktemp -d)" &&
  git clone --depth 1 https://github.com/getkono/bx "$src" &&
  mkdir -p "$config" &&
  cp -R "$src/examples/starter" "$config/bx" &&
  bx init
```

bx installs no tools, so install starship yourself. Until you do, the prompt is
left out and shells still start; `plan` and `apply` report the activation as
blocked and exit 2. Run `bx apply` once it is installed.

A `~/.config/starship.toml` or `~/.inputrc` you already have is reported as a
conflict, left as it is, and exits 2 on every run until you settle it. To keep
yours, delete the whole `[[target]]` or `[keybindings]` section, its keys too,
from your copy of `bx.toml`. Deleting `[keybindings]` also removes those bindings
from zsh.

The declarations are not only for zsh. The alias and keybindings also reach bash,
through `~/.bashrc` and `~/.inputrc` (and `~/.bash_profile` on macOS), and
readline-linked programs read `~/.inputrc` too. The prompt is zsh-only. `bx sync`
needs the copy to be a git repository with a remote, which the copy does not
start with.

## Commands

There are fourteen. You should not need a manual: bare `bx` prints the help.

| | |
|---|---|
| `bx status` | where this machine stands, as `git status` says it: the config repo's branch against its upstream, what `apply` would write, files edited here since bx wrote them, tracked files for `bx sync` to carry, what is no longer declared, and what needs attention; `--short` is one line per row that is not unchanged |
| `bx init` | guided setup |
| `bx add PATH` | begin managing a config file, or a directory of them; for a file bx manages that you edited, save your edit into the repo, merging it with the repo's change when both moved, once you confirm the diff (`--yes` asks nothing) |
| `bx rm PATH` | stop managing it, and restore the original, once you confirm what it shows (`--yes` asks nothing) |
| `bx plan` | the diff `apply` would make |
| `bx apply` | converge this machine to the repo |
| `bx sync` | pull, apply, carry this machine's copies of tracked files into the repo and commit them, push — no git knowledge required |
| `bx update` | everything `bx sync` does, and move [externals](#externals) that follow a branch to its new commits: pull, look, lock and commit, apply and carry tracked files, push |
| `bx upgrade` | everything `bx update` does, and move [pinned externals](#externals) to their newest release, rewriting `rev` where it is declared; then say whether `bx self-upgrade` has a newer bx |
| `bx secret list` | list declared secrets, and whether each decrypts here |
| `bx doctor` | missing tools, unanswered values, damaged state, and what else needs a look; changes nothing |
| `bx abandon` | set aside an [interrupted session](#idempotent-and-reversible) that recovery cannot finish, touching no other file |
| `bx shell-init` | the one line for your shell rc — not built yet |
| `bx self-upgrade` | install the latest release over this one; `--check` only looks, `--force` reinstalls even when this one is not older |

`init`, `apply`, `sync`, `update` and `upgrade` take `--yes`, and `init` takes
`--set NAME=VALUE` for each value it would ask for, so all five run without a
terminal. `bx update --check` only looks, exiting `2` when something is new,
and `1` when nothing is but a followed external could not be checked
(its remote unreachable, or without the branch it follows); it fetches the
config repo's upstream without pulling it, so a commit another machine
already locked is reported as one `bx sync` brings in rather than as new; an
upstream it cannot fetch is said, and judged against this machine's
`bx.lock`, without changing the exit status.
`bx update PATH…` and `bx upgrade PATH…` act on only those externals, named by
path; with none, `update` acts on every followed one and `upgrade` on every
one. `bx update --snooze` puts the next question off. `bx upgrade --check` is
`bx update --check`, then the same look at each pinned external, then
`bx self-upgrade --check`: it exits `2` when any of them finds something
newer, and otherwise `1` when any could not look.

`add` and `rm` need the file or directory to act on; without one they refuse
and point you at `bx init`, which offers the config already on the machine.

`bx secret list` reads; nothing under `bx secret` writes. Who secrets are
encrypted to is the `recipients` list under `[secrets]` in `bx.toml` or a
module, edited by hand, and a secret is encrypted or re-encrypted to them with
`age -e`. What decrypts them here is the `identity` under `[secrets]` in
`local.toml`, `~/.ssh/id_ed25519` when it names none: an age identity file, as
`age-keygen` or `age -p` writes it, or any ssh private key age reads. A
passphrase-protected one is never asked for by `plan` or `apply`; only
`bx secret list` asks, and only at a terminal, once per secret; Esc at the
prompt lists the rest as locked without asking again.

### Reading a plan

Nine symbols, and none of them is "destroy". Removing a declaration takes back
what bx wrote for it, and only that: `-` undoes a write exactly as `bx rm`
would, and only while the file is still byte for byte what bx left. The other
slots go to the cases that actually matter for a tool that must not be
invasive: something it does not own is in the way, something a target needs is
missing, and a file it wrote is no longer declared but edited since, which makes
it yours.

```
  +  create     it does not exist yet
  ~  modify     bx owns it and the content differs — or it already holds
                exactly what bx wants, and bx takes ownership of it
                without changing a byte, so `bx rm` leaves it in place.
                Also a tracked file deleted from the repo since the last
                sync while this machine's copy is still as the two agreed:
                `apply` removes this machine's copy too, and `bx rm` puts
                it back unless bx itself created that copy
  -  undo       bx wrote it, the configuration no longer declares it, and
                it is still exactly what bx left: bx takes it back as
                `bx rm` would. A file bx created is removed with the
                directories it made for it, one it replaced gets its earlier
                bytes and mode back, a link is unlinked, and a checkout
                holding nothing its remote lacks, not even a file git
                ignores, is removed. The diff shows sizes only, since a
                removed file may have been a secret.
  ^  release    bx wrote it, the configuration no longer declares it, and
                there is nothing to take back: you edited it since, so it is
                yours now, or it is already gone or already what bx would
                put back, or it is in the config repo, which is git's to
                keep. Kept byte for byte; bx only stops managing it.
  <  sync       a tracked file this machine changed; `bx sync` carries
                this machine's copy into the repo and commits it. Also one
                this machine deleted while the repo's copy is still as the
                two agreed: `bx sync` removes the repo's copy and commits
                the removal, and `bx rm` puts it back unless bx itself
                created that copy
  !  conflict   it exists, differs, and bx does not own it — or you edited
                bx's output. Reported and skipped, never overwritten, unless
                you answer `apply`'s question about an edited file with
                "take bx's"; your bytes are kept for `bx rm`. Also a file or
                link bx made that you deleted while the configuration now
                wants something else there, or a tracked file deleted on one
                side since the last sync and changed on the other: git's
                modify/delete conflict. Nothing is re-created unless you
                answer "restore bx's".
  ?  blocked    something it needs is missing: a value with no answer, or
                one switched off or invalid; a secret that does not decrypt
                here; a followed external `bx.lock` holds no commit for; an
                external whose clone or fetch failed during `apply`, and a
                link that needed its commit; a variable bx may not set; a
                shape bx does not support; or, for a tool activation, the
                tool. Reported and skipped while everything else is
                applied. A missing tool never blocks its own config file,
                which is written before the tool is installed.
  *  undeclared bx wrote it and the configuration no longer declares it,
                but bx will not take it back: the configuration declares
                nothing at all, which is what an emptied `bx.toml` looks
                like; it cannot be looked at; or it is a checkout holding
                work, a file git ignores included. Left exactly as it is;
                `bx rm` releases it.
  =  unchanged  already converged (hidden unless you ask). Also a file or
                link bx made that you deleted while the configuration still
                wants exactly what bx made: your deletion stands, as in git.
                Shown like `git status`'s `deleted:`, never pending, and
                `apply` asks at a terminal whether to restore it. Also, and
                shown too, a target whose question you answered by keeping
                your edit, mode, target or deletion, until either side
                changes.
```

`plan` and `apply` compute this with the same code, so `apply` can never do work
`plan` did not show you.

Under each row, a changed file's diff is headed by one line ruled to the
terminal's width, naming the two sides, and each line carries its old and new
line numbers:

```
  ~ ~/.gitconfig  (~/.config/bx/bx.toml:4)
    ── ~/.gitconfig (on disk → bx) ─────────────────────────────────────────────
    @@ -2,3 +2,3 @@
    2 2 │  [user]
    3   │ -  name = alice
      3 │ +  name = bob
    4 4 │    email = me@example.com
```

On a terminal the removed and added lines are red and green, and the words an
edited line changed are shown in reverse video. A plan taller than the terminal
goes through `$BX_PAGER`, else `$PAGER`, else `less -FRX`, and `apply` asks its
question once the pager exits; set `BX_PAGER=` (empty) to never page. Piped, or
with `NO_COLOR` set, the output is plain text with no escape sequences and is
never paged: the row symbols and the closing `Plan:` line read the same either
way.

### Exit codes

`plan` follows the `diff` convention, so it is usable from CI, a prompt segment,
or a login banner without anyone parsing its output:

| | |
|---|---|
| `0` | converged — nothing to do; for `plan` and `apply`, also when the only rows are `<`, which are `bx sync`'s to carry |
| `1` | error |
| `2` | changes pending, or a conflict or blocked target needs a decision |
| `64` | the command line could not be parsed — an unknown command or flag, a missing argument, or flags that conflict; nothing was run |
| `130` | you left a question with Esc or Ctrl-C; what was on offer was not done |

`bx status` exits as `plan` does. The other commands use the same codes. `bx add` exits `2` when it refused a
path or a merge it wrote conflicts, `bx rm` when a conflict left something as
it was, `bx doctor` when it has a finding, no config repo at all among them, and
`bx self-upgrade --check` when a newer release exists. `bx sync` exits `2`
when it was declined and did not carry the `<` rows it announced, and
`bx update` and `bx upgrade` when declined, even when all they offered was a
change to `bx.lock`. Without `--yes` and with no terminal to ask on, `apply`,
`sync`, `update` and `upgrade` show what they would do and, where there is
something to confirm, refuse it and exit `1`; with nothing to confirm they run
to the end.

## Does it replace your dotfiles manager?

Yes. `bx` delivers and tracks your dotfiles — whole files, managed regions,
symlinks, tracked files, secrets and externals — reversibly and idempotently,
and it also manages your tools, their activations and your shell integration.

That comes with one trade-off. A plain dotfiles manager copies files and is
then out of the picture. To keep the result hermetic and deterministic, `bx`
generates your shell integration — environment, `PATH`, activations, aliases,
functions, plugins and keybindings — into its own files and sources them from
one managed region in your rc file, so the code `bx` generated runs at every
shell start for its features to work.

That cost is measured, not taken on faith. It is benchmarked in CI on Linux
and macOS and gated at a 5 ms budget (`mise run bench`; see
[`bench/README.md`](bench/README.md)). The lines `bx` generates spawn no
process and read no configuration file, and a cached activation replaces
running each tool's `eval "$(tool init)"`, which usually costs a shell start
more than sourcing what it printed. [Fast enough to forget](#fast-enough-to-forget)
says what the budget covers.

## Requirements

### Your bytes, always

- `bx` never deletes or rewrites a byte you wrote. Its writes land in delimited
  managed regions, or in files it owns because you said so.
- What it wrote, it takes back once nothing declares it: a file still exactly
  as `bx` left it is removed or restored as `bx rm` would, in the same
  journalled session as every other write, and one you edited since is kept
  as it is and stops being managed. A configuration that declares nothing at
  all takes back nothing.
- Every integration attaches at the target tool's **own** documented extension
  point — an `[include]` in `.gitconfig`, an `Include` in `.ssh/config`, mise's
  own config directory, one `source` line in `.zshrc`.
- `bx` never points a tool at a `bx`-owned directory, and never sets an
  environment variable that moves a tool's config, data, or cache outside a root
  you declared: declare your scratch mount as a root and your toolchain caches
  may live there; declare nothing and nothing moves. Values that only say what
  a tool runs, where it looks or what it connects to need no root, but none
  may point inside a directory `bx` owns. The full rule is the module
  documentation of [`src/env_guard.rs`](src/env_guard.rs).
- Uninstalling is a supported operation, not an afterthought.

### Idempotent and reversible

- Running `apply` twice changes nothing the second time.
- `plan` shows a real diff before anything is written. Nothing is written
  without it being shown first.
- Every write is journalled and recorded, including the original bytes of
  whatever it replaced, so `bx rm` restores exactly those bytes and that file
  mode. It does not restore a replaced file's extended attributes, POSIX ACL,
  SELinux label, owner and group, or timestamps: replacing a file creates a new
  one, and none of these are recorded.
- An interrupted `apply` is detected on the next run and rolled back: a
  read-only command reports it, and the next writing command undoes it before
  it does anything else. No torn files, ever, and no half-applied plan left
  standing.
- A rollback never overwrites what you changed since. When a file the
  interrupted session was writing has been edited, removed, or put out of
  reach, `bx plan` reports it and `bx apply` and `bx rm` refuse, naming the
  file. Put it back as it was, or run `bx abandon`: it sets the
  interrupted session aside and touches no other file, and `plan` then
  reports whatever bx cannot account for as a conflict — skipped, never
  overwritten.
- Two `bx` processes cannot corrupt each other.

### Opinionated, to avoid surprises

- One way to do each thing. Configuration is data, not a program: there is no
  template language, no conditionals, no loops, no scripting hooks that can
  diverge between machines.
- Content that must differ per machine is a declared option or a declared
  value — never a branch hidden inside a config file.
- Paths are stored portably and rendered per machine, so a config repo moves to
  a machine with a different `$HOME` without edits.
- `bx` owns the **order** in which shell integrations load, declaratively.
  Ordering bugs between a version manager, a PATH edit, and a completion system
  are a solved problem, not yours.

### Your repo, your data

- All configuration lives in an ordinary git repo you can read, edit, review,
  and host wherever you like. `bx` is not required to understand it.
- Editing the repo by hand and running a `bx` command are the same operation:
  commands edit the same files, preserving your comments and formatting.
- **Nothing user-specific is ever committed.** Identity, hostnames, absolute
  paths, and per-machine choices are asked for at setup and stay on the machine.
- **No cleartext secret is ever committed.** Secrets are encrypted at rest with
  a key that never enters the repo, `bx` decrypts one only into its target,
  and `bx add` refuses the files at a fixed list of paths known to hold
  credentials. Nothing reads a file's content for one, and nothing scans what
  you commit by hand.
- A secret is delivered into a private-mode file.
- Adopting existing config is lossless: your current files are taken verbatim,
  so a fresh machine reproduces the one you have, not a skeleton of it.

### Drift is surfaced, never resolved behind your back

- A managed file edited by hand is a conflict: `plan` and `apply` report it,
  and `apply` skips it, leaving your edit exactly as it is.
- At a terminal, `apply` and `sync` ask about each file bx owns whole that you
  edited since bx wrote it: keep your edit (the default), take bx's bytes, or
  show a three-way diff — what bx wrote against what is on disk, then against
  what bx wants — where bx kept what it wrote, and otherwise show its row's
  diff again. Taking bx's bytes keeps yours, and `bx rm` puts them back
  exactly. They ask the same about a file bx owns whole whose mode you
  changed, about bx's region in a file of yours that you edited between its
  markers, and about a symlink bx made that you pointed elsewhere, each in its
  own words; showing one of these shows its row's diff again. Taking bx's
  keeps your mode, your whole file, or your link's target, and `bx rm` puts
  that back exactly. Keeping yours is remembered: the row says you kept it,
  nothing is pending, `bx sync` pushes, and nothing is asked again until the
  file or what bx wants there changes. With `--yes`, or
  with no terminal, nothing is asked and every edit is kept for that run
  only: nothing was answered, so nothing is remembered, the row stays a
  conflict, `bx sync` does not push, and the next run at a terminal asks.
  Any other
  conflict you settle by hand, in the file or in your configuration, and the
  next `plan` reads what you decided.
- An edit you want everywhere goes into the repo the way `git add` stages
  one: `bx add PATH` on a file bx manages writes your bytes into its declared
  body — the repo file a `file` body names, or the `content` of an inline one,
  edited in place in the layer that declares it — and a mode you set into
  its `mode`, then records them as what bx wrote, so the next `plan` is
  empty and `bx sync` commits and pushes the save. Where the repo changed
  too, bx merges the two with your `git merge-file`, from the copy it kept of
  what it last wrote: a clean merge is written to the repo and to your file,
  whose bytes `bx rm` puts back; a conflicting one changes nothing in the
  repo, and once you confirm writes the conflict markers into your file, for
  you to resolve and `bx add` again. It shows the diffs first and asks
  (`--yes` asks nothing; with no terminal it saves nothing). It refuses a
  secret, a generated file, a region or include line, a tracked file (which
  `bx sync` carries already), an inline content with a `{{name}}` in it, a
  repo file another target also delivers, naming that target, and a repo
  file holding changes you have not committed, so the commit `bx sync`
  makes holds only the save. At a
  terminal, `apply`'s question about an edited file offers the same save, or
  the merge where it is clean.
- A file or link bx made that you deleted is never silently re-created. While
  the configuration still wants what bx made there, the deletion stands; once
  it wants something else, it is a modify/delete conflict. Either way, at a
  terminal, `apply` and `sync` ask whether to keep it deleted (the default) or
  restore bx's, and can show what restoring writes; keeping it deleted is
  remembered the same way, and `--yes` or no terminal
  keeps it deleted for that run, remembering nothing. A file bx
  generates for itself under `~/.local/share/bx` — a shell fragment, or a zsh
  activation's file and its `.zwc` — holds nothing of yours, and a deleted one
  is re-created.
- A file you brought to exactly what bx wants is recorded as bx's again, so
  the next change to its body is bx's to make, not a conflict.
- `doctor` reports a declared tool that is not on `PATH`, a required value with
  no answer, a damaged state file, an interrupted or running session, a
  directory wider than a private file in it, a declared optional source that is
  not readable, a unit file systemd has not reloaded, enabled or loaded, or that
  has failed (on Linux), bx's LaunchAgent written but not yet loaded by
  launchd (on macOS), a declared reference that is not on disk, a temporary file an
  interrupted write left behind, an external that follows a branch
  `bx.lock` holds no commit for, a `bx.lock` entry nothing follows any more,
  an update stamp that holds no time, a `local.toml` inside the config
  repo, which bx never loads, a `bash` on `PATH` older than 4.4 — macOS's
  is 3.2 — that leaves out bash's question about updates, and a config repo
  with uncommitted changes, commits its upstream lacks, no upstream, a
  detached `HEAD`, or a rebase in progress, or that is behind or has diverged,
  and a followed external's checkout holding local work. With
  `[doctor] login-shell = "zsh"` (or `"bash"`), usually in `local.toml`, it
  also reports an account whose login shell is another, quoting the `chsh`
  that changes it, never running it, and a session whose `$SHELL` still names
  the old one. It has no notion of a cache's size limit or of
  an integration gone stale, and reports neither.

### Fast enough to forget

- `bx` runs at every shell start and must be unmeasurable. Its budget is **5 ms**
  and the budget is enforced by a benchmark in CI, not by good intentions.
- The lines `bx` generates for shell startup spawn no process and parse no
  configuration file. A tool's cached activation output is sourced exactly as
  the tool printed it, so what that output runs still runs: starship's prints
  `PROMPT2="$(starship prompt --continuation)"`, which starts starship once at
  every shell start, as it would without `bx`. The benchmark always runs it:
  on Linux the budget counts it, and on macOS the benchmark reports its cost
  apart and holds `bx`'s own share to the budget.
  Caching saves running the tool's init; it never changes what the init does.
- For zsh, each tool's cached output is written byte for byte to a file of
  its own under `~/.local/share/bx/activation/`, and `bx` has zsh compile it
  to a `.zwc` beside it, so a shell start loads code zsh already parsed
  instead of parsing the text again. A zsh of another version, or one with
  no `.zwc`, reads the file itself. bash keeps one `eval` of the text, as it
  has no compiled form to gain.
- What need not come before the prompt can come after it. `defer = true` on an
  `[[activation]]`, a `[[source]]` or a `[[plugin]]` has zsh load it once the
  first prompt is up and taking keys, one entry at a time, letting a key you
  type through between two. A command you enter first waits for the rest, so it
  still finds what a tool manager puts on `PATH`, and a shell that shows no
  prompt (`zsh -c`) loads everything in place. Deferred entries keep their
  order but load after everything else, so once any is deferred a
  `terminal = true` plugin must be too. The file is sourced inside a function:
  one that declares a global with a bare `typeset` needs `typeset -g`, or is
  not one to defer. bash has no hook to load behind a prompt, and loads such an
  entry in its place.
- Beyond what your tools' output runs, the one process a shell ever starts on
  its own is an external's background
  check, after the first prompt, and only for an external you set to
  `check = "auto"` once its interval has passed. The benchmark's configuration
  follows no branch, so it never generates the update question; that the
  question starts no process at a prompt with nothing due is held by its unit
  tests.
- Where `bx` can make *your other tools* start faster without changing their
  behaviour, it does.

## Configuration

Your config repo lives wherever you want it; `bx init` proposes
`~/.config/bx`. It contains a manifest of what you manage, the config content
`bx` owns, and your encrypted secrets. It is safe to make public.

Everything specific to you or to one machine — answers, the write record, caches,
and the key that decrypts your secrets — stays outside the repo, on the machine.

**Some machines only.** A `[[target]]`, `[path]` entry, `[[plugin]]`,
`[[activation]]`, `[[external]]`, `[[tool]]` or `[[overlay]]` may say `when` it applies, and
a file in `modules/` may say it once, at the top, for everything in it:

```toml
# modules/macos.toml
when = "os:macos"                 # or ["os:macos", "arch:aarch64"]: all of them

[[target]]
path = "~/.hammerspoon/init.lua"
file = "files/hammerspoon.lua"
```

`when` names what bx decides as it plans: `os:linux`/`os:macos`,
`arch:x86_64`/`arch:aarch64`, `host:NAME`, `user:NAME`, `distro:ID` and
`has:TOOL`. Where it does not hold, the declaration is not declared on that
machine: it overrides nothing an earlier file said, and a file it wrote there
before is taken back, as with `enabled = false`. A test only a
shell can answer (`interactive`, `login`, `ssh`, `env:…`) is refused there,
and so is a top-level `when` in `bx.toml` or `local.toml`.

A target under a directory only one OS reads must be kept to that OS:
`~/.config/systemd/user/` and `~/.config/environment.d/` need
`os:linux`, and `~/Library/` needs `os:macos`, in the target's own `when`
or its module's. Without it the configuration is refused as it loads, on
every OS, so you learn on the machine you wrote it on. `~/library/` in
any other case is `~/Library/` on macOS, so it needs an `os:` too. `bx add`
writes the `when` itself. A path that gets there only through a `{{name}}`
is judged once the value is answered: a committed `default` that leads
there is refused, and an answer in `local.toml` holds that target back.

An `[[env]]` variable of `kind = "environment"` or `"gui"`, which reaches
the programs your graphical session starts, needs no `when`: bx writes it to
`~/.config/environment.d/50-bx.conf` on Linux, and on macOS to a LaunchAgent,
`~/Library/LaunchAgents/dev.bx.environment.plist`, that runs
`launchctl setenv` at login. `apply` loads nothing, so it takes effect at the
next login; `bx doctor` says until then that launchd has not loaded it.

**One machine adds to a shared file.** A JSON or TOML file every machine
shares can take additions on some machines only, without a second copy of the
file. An `[[overlay]]` names the target and a fragment in the same syntax:

```toml
# modules/buildhost.toml
when = "host:build1"

[[overlay]]
name = "subagent-stop-hook"
path = "~/.claude/settings.json"            # a [[target]] declared elsewhere
file = "files/claude/subagent-stop.json"    # or content = "…"
```

Where it applies, `plan` merges the fragment into the shared body and shows
what it adds as its own part of the change; everywhere else the file is the
shared body, byte for byte, and an edit to the shared body reaches both.
Objects and tables merge key by key, an array gets the overlay's elements
appended unless it already holds them, and a key both set differently blocks
the target with a message naming it rather than picking one. Every account on
`build1` gets it from the committed module; one opts out with `name` and
`enabled = false` in its own `local.toml`. Take the overlay away and the next
`apply` gives the shared body back.

When a tool rewrites the file — Claude Code rewrites `settings.json` — `bx
add` saves only the shared part of the edit into the repo: what the overlays
added is taken out first, and an addition the tool changed is refused rather
than saved, so nothing one machine adds reaches the others. bx never writes an
overlay's own file. An overlay may name a whole file bx owns with a `file` or
`content` body, applied and not tracked; the full statement is in
[`src/config/overlay.rs`](src/config/overlay.rs).

## Externals

A git repository you want on every machine — a zsh plugin, a theme, a
collection of agent skills — is an `[[external]]`: `bx` clones it where you
say, keeps it at one commit, and never moves it without showing you first.
It is the job git submodules do, without a superproject.

```toml
[[external]]
path   = "~/.local/share/skills"            # where the checkout lives
url    = "git@github.com:you/skills.git"     # https or ssh; credentials stay in git
branch = "master"                            # follow a branch…
# rev  = "0e810e5afa27acbd074398eefbe28d13005dbc15"   # …or pin a commit

[[external.link]]                            # put its children where a tool looks
from    = "skills/*"
to      = "~/.claude/skills/*"
require = "SKILL.md"
```

**Pinned or followed.** An external says exactly one of `rev` and `branch`.
A pinned one moves only when its `rev` changes — by your hand, or by
`bx upgrade`, which shows you the edit first: the form for code you review
before it runs. A followed one is kept at the commit `bx.lock` holds — a file
beside `bx.toml`, committed with it, so every machine checks out the same
commit — and `bx update` is the only thing that moves it. Until `bx update`
has locked it, `plan` reports it blocked. Because `bx.lock` is shared, a
follow only your `local.toml` declares, or one it points at another url or
branch than the committed config does, is never locked: pin it with `rev`,
or move a follow only `local.toml` declares into a committed file.

**`bx update`** brings the config repo level with its upstream, asks each
followed branch where it is now, lists the new commits, and shows the plan the
new lock would make. Once you approve, it writes and commits `bx.lock` *before*
it moves any checkout, then applies as `bx sync` does — carrying this
machine's copies of tracked files into the repo and committing them — and
pushes both commits to the branch's upstream, never forcing, so there is
nothing left for a `bx sync` to do; a push the remote refuses is reported, and the commits
wait for `bx sync` — or, when the upstream moved in the meantime, for another
`bx update`, which replays them on top, since `bx sync` refuses the diverged
branch. If another
machine pushed first, `bx update` replays this machine's own unpushed lock and
carry commits on top of theirs; when both changed `bx.lock` or the same tracked
file, or any other commit is
local, it changes nothing and says how to reconcile. A new commit
is locked only once it is shown to descend from the one locked before, so a
branch whose history was rewritten is reported and never locked. `plan` and
`apply` never ask a remote where a branch is: they read the lock, and `apply`
fetches only the commit it names.

**`bx upgrade`** does everything `bx update` does, and also asks each pinned
external's remote for its release tags — `v1.2.3` or `1.2.3`; a pre-release
such as `v2.0.0-rc.1` is not one — and offers the newest. It shows the edit
of `rev` in the file that declares it, as a diff, before the plan of the
checkouts that edit moves; once you approve, it commits `bx.lock` and then
the rewritten files, both before any checkout moves, and pushes them with the
rest. A `rev` your `local.toml` declares is rewritten there and never
committed. A remote with no release tag offers its default branch's tip
instead. Either way a commit is offered only once it is shown to descend from
the one pinned, since `apply` moves a checkout only forward: a newer release
cut from another line is reported and left for you. A file with changes you
have not committed is refused, as `bx update` refuses an edited `bx.lock`.
Last, `bx upgrade` says whether a newer bx is released; installing it is
`bx self-upgrade`'s.

**Links.** Each `[[external.link]]` turns every child directory of `from` in
the locked commit into a symlink of the same name in `to`, so a new skill
upstream becomes a new link on the next update and the link to a removed one
is taken back by the next `apply`. A link never replaces a file or link
you made; it is reported as a conflict instead. A `to` at, inside or above any
external's checkout is refused when the configuration loads.

**When bx asks.** zsh or bash asks at a prompt, about each offer or question
at most once per shell:

| the external says | what happens |
|---|---|
| `check = "ask"` (the default) | once `[update] interval` (default `7d`) has passed, the prompt asks whether to check now; nothing reaches the network until you answer `y` |
| `check = "auto"`, with its own `interval` | once that interval has passed, the shell starts one quiet, time-bounded check after its first prompt, and a later prompt offers whatever it found; nothing is applied until you answer `y` |

Answering any key but `y` puts the question off for one interval. One answer,
in any shell, settles the question for every shell: a shell asking the same
thing at that moment stops and says `bx: answered in another shell`, and a
shell opened afterwards does not ask. A prompt nobody answers gives up after
`BX_UPDATE_PROMPT_TIMEOUT` seconds (default `60`), writes nothing and puts
nothing off, so a later shell asks again; the shell that timed out asks again
only once a check finds something else. Nothing
asks, and nothing is checked, unless the shell is interactive with a terminal
on both ends: a script, `zsh -c`, `bash -c`, a service, continuous integration
(`CI`), and coding agents (`CLAUDECODE`, `CODEX_SANDBOX`, `GEMINI_CLI`,
`CURSOR_AGENT`) never see a question. Set `BX_NO_UPDATE_PROMPT=1` to never be
asked. bx cannot tell a metered or mobile connection from any other, which is
why the default is to ask first. bash asks through `PROMPT_COMMAND`, which bx
only appends to, keeping the status your prompt shows; a bash whose
`PROMPT_COMMAND` is exported or read-only, or a bash older than 4.4, is not
asked — `bx doctor` names the second — and `bx update` and
`bx update --check` work there as anywhere. If a
line after bx's region exports `PROMPT_COMMAND`, a child bash inherits bx's
entry, which does nothing there.

## Feedback

Report a bug or request a feature, including a new architecture, distribution,
or shell, through [the issue forms](https://github.com/getkono/bx/issues/new/choose).
Report a security vulnerability
[privately](https://github.com/getkono/bx/security/advisories/new), never in a
public issue.

## License

MIT
