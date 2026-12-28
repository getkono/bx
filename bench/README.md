# Startup benchmark

`bx` is on every shell start, so "fast enough to forget" is a product
requirement — and an unmeasured requirement is one that regresses. `mise run
bench` is the external profile that keeps it honest, and CI fails on a
regression on both platforms bx supports: the `Shell startup budget` job runs
it on Linux, where spawns are counted through `/proc`, and
`Shell startup budget (macOS)` runs it on macOS, holding bash to the system's
`/bin/bash` 3.2, where they are counted through kqueue. `run.sh`
prints which way it counted, and the macOS job fails unless that line names
kqueue, so neither job can pass with the trace skipped. Each uploads its
result as its own artifact, `startup-benchmark` and `startup-benchmark-macos`.

```
mise run bench
```

It measures bytes bx itself generated. The task builds the release binary, and
`run.sh` has that binary apply the example configuration in `fixtures/bx` to a
scratch home; the shells measured are the zsh and the bash that home starts. A
bench that could run without a binary would pass by measuring nothing, so
`run.sh` refuses to start without one (`BX_BIN` names another).

## What it measures

Everything below is measured for zsh and for bash alike.

**`overhead`** — `baseline` vs the same rc file after `bx apply`: bx's region
in `~/.zshrc` or `~/.bashrc`, the interactive file that region sources, and
for zsh the `~/.zshenv` fragment, with the example's four activations cached
— into the interactive file for bash, and for zsh into a file each under
`~/.local/share/bx/activation/` with the `.zwc` zsh compiled beside it — and
the hook that asks about a followed external's updates defined and registered
in the interactive file. What bx's generated files cost. The bench refuses to
measure a zsh activation file with no `.zwc` beside it, so zsh's numbers are
always those of the compiled form a zsh start loads.
**Gated** at `BX_BUDGET_MS` (default 5), for each shell; on macOS the gated
home leaves out the tool's spawn, as `spawn` below says. The bench refuses to
measure when either interactive file lacks the hook, so the number always
includes it.

**`noise`** — printed under each `overhead`: how far that median moves by
chance on this machine, estimated from the starts that differ only by chance,
each round's two `baseline` starts. The median absolute deviation of their
differences, times 1.4826, is a robust estimate of their standard deviation;
that is √2 times a round's, and the median of `BX_BENCH_ROUNDS` rounds
deviates about 1.2533 / √rounds times as much again. The noise is twice that.
It decides how an `overhead` over budget fails, never whether one passes:

- over budget by more than the noise, it fails at once;
- over budget within the noise, that shell is measured again in as many fresh
  rounds, and fails only if the repeat is over budget too, whatever its noise;
- under budget, it passes. The budget never moves, so a pass always reads an
  overhead under it.

A macOS runner's zsh `baseline` is 35-40 ms, against about 15 ms on Linux, so
the 5 ms budget is a much smaller share of what is measured there: the same
generated files have read 1.70 ms on one macOS runner and 5.12 ms on another.
A real regression is over budget in both readings, or beyond the noise in the
first; one slow spell is rarely either.

**`spawns`** — invariant 6 says the lines bx generates for the startup path
spawn no process, and the bench holds it twice. Its one exception is a tool's
cached activation output, which bx sources as the tool printed it: the stub
starship ends its output as the real one does, with
`PROMPT2="$(starship prompt --continuation)"` (`PS2` for bash), so every start
spawns the stub once and the overhead above counts it (on Linux; macOS
reports it apart, as *Stub tools* below says). bx caches each output
verbatim: for zsh in a file of its own under `~/.local/share/bx/activation/`,
which the interactive file sources with one guarded line under a
`# bx activation: NAME` line, and for bash as one single-quoted `eval` under
that line. So zsh's activation files, and the block each such line opens — the
source line, or the lines up to the one that closes the `eval`'s quote — are
the tools' output, and the rest is bx's own lines. Read: bx's own
lines, comments aside, must hold no command substitution, which covers
branches this home never takes, and the cached output must hold exactly as
many as the stub tools print themselves, so a substitution bx added inside it
fails too; it counts the hand-written rc files' four as well, so a pattern that
finds nothing is known to work. Traced: the shell runs bx's lines alone — the
regions, cut out of the rc files, in the bx home, sourcing copies of bx's
generated files with the cached output split out — and the processes it
started are counted,
each way 0 exactly when bx's own lines started nothing, whatever else the machine
is doing. On Linux, once they are done and it has waited, the shell reads its
own `/proc/$$/stat` with builtins: a shell carries the page faults of every
child it waited for in that file's `cminflt`, and no process runs without
faulting. On macOS, which has no `/proc` and whose shells' builtins expose no
child page faults, a small Python tracer starts the shell and counts its forks
through a kqueue `NOTE_FORK` filter it registers before the shell's first
line runs; every command and subshell a shell starts begins as a fork. The
hand-written rc files' activation lines, traced the same way, must read
above 0, and so, where the spawn is counted, must bx's regions traced with the
cached output left in, so
the spawn the tools' output makes is known to be measured. **Gated**: any
spawn from bx's own lines is a failure.

**`reads`** — invariant 6 says bx's startup lines parse no configuration file.
Every file under the bx home's `~/.config` and `~/.local/state` — bx's config
repo, its `local.toml` and state, and the tool configs it delivered — has its
access time set into the past, and each shell's traced start must leave all
of them unread. Linux's `relatime` and macOS's default APFS mounts both record
such a read, and BSD `find -newerat` and `touch -a -t` behave as GNU's do. A
read the harness makes first proves the filesystem records reads; on a
`noatime` mount the bench refuses to run (set `TMPDIR` elsewhere). **Gated**:
any read is a failure.

**`net`** — a hand-written rc file that activates the same four tools with
`eval "$(tool init zsh)"` or `bash`, against bx's. **Reported, never gated**:
which tools you integrate is your choice, so any threshold here would be
arbitrary. For zsh both homes activate the tools' real output, as *Captured
output* below says; bash's read the stubs' own.

**`prompt`** — zsh only: the same two homes as zsh's `net`, each timed to its
first prompt rather than to `-c exit`. The shell reads its commands from an
input holding `exit`, so before it reads that line it runs its `precmd` hooks
(mise's and starship's) and expands `PROMPT`, which starts starship. At the
first prompt mise's hook spawns `mise hook-env` only if something after
activation changed `PATH` or a `MISE_*` variable; otherwise it returns without
spawning. `RPROMPT` is drawn only by the line editor,
which a start without a terminal does not run, so its spawn is not counted.
**Reported, never gated**, as `net` is.

**`terminal`** — zsh only: bx's home with the real output, and the same home
with every entry but starship marked `defer = true`, each started on a
pseudo-terminal by `terminal.py` and timed until its line editor takes keys.
That is the wait a person feels, and the only measurement where a deferral
shows: with no terminal a deferred entry loads in place. The two homes take
turns, first on the machine as it is and then with one busy loop per CPU.
**Reported, never gated**, as `net` is. `BX_BENCH_TERMINAL_RUNS` (default 20)
sets the starts per home and load.

**`spawn`** — on macOS only, where the gated `overhead` is bx's own share: the
bx home against `own`, the same home without the stub starship's continuation
spawn, so what that spawn costs. **Reported, never gated**, as a blue line: the
spawn is the tool's, and bx does not control it.

## Why the result is trustworthy

- **Hermetic.** A scratch home per fixture, and `env -i` for every shell and
  every `bx` run; the developer's real config is never sourced. Each shell
  skips the machine's system-wide startup files too (`zsh -d`, and
  `bash --rcfile`, which also skips `/etc/bash.bashrc` where bash reads one).
  The number is about bx, not about the machine.
- **Converged.** `bx apply` must exit 0 and the `bx plan` after it must too, so
  what is measured is exactly what bx leaves in place.
- **Stub tools.** `stubs/` stands in for starship, zoxide, mise and fzf,
  emitting init blocks of representative size. The measurement does not depend
  on which tools happen to be installed, and the fork-and-exec cost that
  `eval "$(…)"` pays is real. The starship stub also emits the spawn the
  real starship's output makes at every start, so the cached path pays it
  too. What that spawn starts is native, as the real starship is:
  `stubs/starship.c`, which the bench compiles with `cc` onto the front
  of its scratch `PATH`, answers `starship prompt` itself and hands every
  other command to the shell stub. Answered by the shell stub, the spawn would
  cost starting `/bin/sh`, many times a native program's start on macOS. It is
  C, linking only libc, so the budget counts what any native program's spawn
  costs, the part no tool can avoid, and not a language runtime's start-up.
  Every start runs the spawn on macOS too, but there the gate reads bx's own
  share: one fork and exec costs about 3 ms on CI's macOS runner, and with
  the stub tools' init text that leaves no room for it in 5 ms, and the spawn
  is the tool's, which bx does not control. The gated fixture is `own`, a
  copy of the bx home whose cached starship output sets the continuation
  prompt to the stub's text instead of starting the stub, zsh's activation
  file compiled again as bx compiles it, since zsh reads a file newer than
  its `.zwc` in place of it. The spawn's cost,
  the bx home against `own`, is printed as a blue `spawn` line (plain under
  `NO_COLOR`) and never gated.
- **The stub output is real shell**, not comments, so the shell genuinely
  parses it; and it is shell zsh and bash both run cleanly, since the example
  activates each tool for both.
- **Captured output.** The stubs' own output is a few kilobytes of plain
  functions, and the real tools print far more and do work as it loads: mise's
  output runs `mise hook-env` and two command substitutions, and fzf's opens
  and closes with a capture of the shell's options. So zsh's `net` and `prompt`
  read two more homes, `legacy-real` and `bx-real`, in which each stub prints
  the real tool's output captured in `tests/fixtures/activation/` instead of
  its own: `BX_BENCH_CAPTURED`, set in those homes and in the `bx apply` of
  `bx-real`, names that directory. The stubs put themselves in place of the
  capturing machine's paths, and the stub mise prints the `PATH` it ran with,
  as the real one prints the `PATH` it inherited. They stay hermetic: the stub
  mise answers `mise hook-env` itself, and the native starship stub answers
  every prompt, so nothing needs the real tools installed. The run refuses to
  measure unless bx cached every tool's captured output in `bx-real`. The gated
  measurements keep the stubs' own output: the captured output's load-time
  work is the tools', which bx does not control, and the budget is about bx.
- **Primed.** Each fixture runs once before timing so `compinit`'s dump exists,
  and the `net` measurement warms up further before recording.
- **Medians.** The gate reads a median of differences, so a start the
  scheduler happened to delay does not move the number it reads.
- **Interleaved.** A shared CI runner moves the same start by more than the
  budget from one start to the next, and a macOS runner holds a slow spell for
  a fraction of a second, so a difference of two blocks of runs would carry
  that drift. The `overhead` is measured in `BX_BENCH_ROUNDS` rounds (default
  half of `BX_BENCH_RUNS`, rounded up) of four single starts, mirrored:
  `baseline bx bx baseline`, then `bx baseline baseline bx`. A round's
  difference is the mean of its two `bx` starts less the mean of its two
  `baseline` starts, so a drift steady across the round cancels, and the gate
  reads the median of the rounds' differences, so a round a spell broke into
  is outvoted.

The example's pinned external and its secret are switched off in the bench's
`local.toml`: one would clone over the network and the other needs a key, and
neither is on the startup path. `tests/acceptance.rs` applies both.

The example's followed external stays on, because following a branch is what
generates the update-prompt hook, and the hook is on the startup path. It
never reaches the network: `run.sh` makes a one-commit upstream in the scratch
directory, the bx home's `~/.gitconfig` redirects the declared url to it with
`url.<base>.insteadOf`, and the copy's `bx.lock` holds that upstream's commit
in place of the published one.

## The example configuration

`fixtures/bx` is a complete config repo, shaped like a real dotfiles
repository ported to bx, with nothing in it that names an account, a machine,
a mount or a key: `bx.toml` and `modules/*.toml` declare it, `bx.lock` holds
the commit its followed external is locked to, and `home/` holds the file
bodies. `tests/acceptance.rs` applies it with the real binary and
holds it to the invariants end to end, and walks it for anything
account-specific.

`fixtures/bx/bx-init.zsh` is not part of it. It is the shell-init snippet
`env_guard`'s `the_init_snippet_is_not_an_environment_fragment` holds to the
no-assignment rule, kept here until a generator emits it; bx reads nothing in
a config repo but its layers and the bodies they name.

## Layout

```
run.sh                    the harness
terminal.py               the timing on a terminal, which hyperfine cannot do
fixtures/baseline/        the account's own zshrc and bashrc, no integrations
fixtures/bx/              the example configuration, applied into a copy of baseline
fixtures/legacy/          baseline + eval "$(tool init)" per tool
stubs/                    stand-ins for starship, zoxide, mise, fzf, printing their
                          own output, or the real tools' from tests/fixtures/activation
results/                  hyperfine JSON per measurement, round and shell (gitignored)
```

`BX_BENCH_RUNS` (default 50) sets the minimum runs per fixture of the `net`
and `prompt` measurements, and the runs per fixture of the `overhead` measurement, two in
each of its rounds. `BX_BENCH_ROUNDS` sets the rounds directly; the macOS job
sets it to 50, since its noisier runner needs more rounds for the same noise,
and a round there is only four zsh or bash starts.
