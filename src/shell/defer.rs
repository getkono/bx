//! Deferred loading: what an entry marked `defer = true` contributes to zsh's
//! interactive file, loaded once the first prompt is up instead of before it.
//!
//! ```toml
//! [[activation]]
//! name    = "fzf"
//! command = ["fzf", "--zsh"]
//! phase   = "completions"
//! defer   = true               # default false; [[source]] and [[plugin]] too
//! ```
//!
//! A completion system, a syntax highlighter or a tool that starts a process
//! as it activates costs every shell start its whole load before the first
//! prompt. Deferred, it costs the prompt nothing: the shell takes keys at once
//! and loads the rest while it waits for one.
//!
//! # When a deferred entry loads
//!
//! - **While the line editor waits for a key**, one entry at a time, so a key
//!   typed meanwhile is handled between two entries rather than after all of
//!   them. The wait is a `zle -F` widget on a descriptor of `/dev/null`, which
//!   is always readable: no process, no timer.
//! - **Before the first command runs**, whatever is left, so a command typed
//!   at once still finds the `PATH` a tool manager builds. A `preexec` hook an
//!   entry adds then runs for that command too.
//! - **In place**, as the file is read, in a shell that will show no prompt
//!   to load behind: `zsh -c`, one whose input is not a terminal, or one on a
//!   `dumb` terminal.
//!
//! # Order
//!
//! Deferred entries load in the order they would have loaded in — phase by
//! phase, and in declaration order within one — but after everything that is
//! not deferred, whatever its phase, in every kind of shell. A terminal plugin
//! loads after everything else, so one that is not deferred while something
//! else is could not keep its claim, and is refused when the configuration
//! loads ([`crate::config::plugin::check_deferred`]).
//!
//! # What an entry sees
//!
//! Its line is the one it would have had, run in a function. zsh reads a
//! sourced file's `typeset` as `local` there, so a file that declares a global
//! without `typeset -g` or `export` loses it: such a file is not one to defer.
//! Aliases are off while an entry loads: the file's own aliases are defined by
//! then, and would otherwise be expanded into the entry's code. A `precmd` hook
//! an entry adds runs once as soon as the entry has loaded, because the prompt
//! it would have run at is already up.
//!
//! # bash
//!
//! bash has no hook that runs while it waits for a key, so `defer` changes
//! nothing there and the entry loads in its phase.
//!
//! # Invariants
//!
//! The scaffolding starts no process and reads no file but the ones the
//! entries name (invariant 6); a deferral moves when a tool's cached output
//! runs, never what it runs. It assigns only its functions' locals, bx's own
//! unexported `BX_` names and zsh's `preexec_functions` hook array
//! (invariant 2), which the tests here hold it to.

/// The section's heading, before the functions.
const HEADING: &str = "\n# bx deferred: loaded in this order once the prompt is up\n";

/// Everything after the function that loads one entry: loading the next,
/// loading what is left, and choosing between the two.
const RUNNER: &str = r#"# Loads the next deferred entry, then runs the precmd hooks it added.
__bx_defer_next() {
  local BX_DEFER_ENTRY=${BX_DEFERRED[1]} BX_DEFER_HOOK
  local -a BX_DEFER_HOOKS
  BX_DEFER_HOOKS=("${precmd_functions[@]}")
  shift BX_DEFERRED
  __bx_defer_load $BX_DEFER_ENTRY
  for BX_DEFER_HOOK in "${precmd_functions[@]}"
  do
    (( ${BX_DEFER_HOOKS[(Ie)$BX_DEFER_HOOK]} )) || $BX_DEFER_HOOK
  done
  return 0
}
# The line editor's, while it waits for a key: one entry, unless keys wait.
__bx_defer_idle() {
  (( PENDING || KEYS_QUEUED_COUNT )) && return 0
  (( ${#BX_DEFERRED} )) && __bx_defer_next
  (( ${#BX_DEFERRED} )) || __bx_defer_done
  return 0
}
# Before a command: every entry left, then the preexec hooks they added.
__bx_defer_rest() {
  local BX_DEFER_RAN
  local -a BX_DEFER_EXEC
  BX_DEFER_EXEC=("${preexec_functions[@]}")
  while (( ${#BX_DEFERRED} ))
  do
    __bx_defer_next
  done
  __bx_defer_done
  for BX_DEFER_RAN in "${preexec_functions[@]}"
  do
    (( ${BX_DEFER_EXEC[(Ie)$BX_DEFER_RAN]} )) || $BX_DEFER_RAN "$@"
  done
  return 0
}
__bx_defer_done() {
  if [[ -n ${BX_DEFER_FD-} ]]; then
    zle -F $BX_DEFER_FD
    exec {BX_DEFER_FD}<&-
    unset BX_DEFER_FD
  fi
  preexec_functions=("${(@)preexec_functions:#__bx_defer_rest}")
}
if [[ -o interactive && -o zle && -t 0 && $TERM != dumb && -z ${ZSH_EXECUTION_STRING+x} ]] \
  && exec {BX_DEFER_FD}</dev/null; then
  typeset -g +x BX_DEFER_FD
  zle -N __bx_defer_idle
  zle -F -w $BX_DEFER_FD __bx_defer_idle
  preexec_functions+=(__bx_defer_rest)
else
  while (( ${#BX_DEFERRED} ))
  do
    __bx_defer_load ${BX_DEFERRED[1]}
    shift BX_DEFERRED
  done
fi
"#;

/// The section loading `bodies`, in order, or nothing when there are none.
///
/// Each body is the text its entry would have added to its phase. It becomes
/// one arm of one `case`, so loading an entry evaluates no string, and zsh
/// parses the file once.
#[must_use]
pub fn render<'a>(bodies: impl IntoIterator<Item = &'a str>) -> String {
    let bodies: Vec<&str> = bodies.into_iter().filter(|b| !b.is_empty()).collect();
    if bodies.is_empty() {
        return String::new();
    }
    let mut out = String::from(HEADING);
    // `{ … } always { … }` rather than an option local to the function, which
    // would undo the options an entry sets.
    out.push_str(
        "__bx_defer_load() {\n  local BX_DEFER_LOAD=$1 BX_DEFER_ALIASES=\n  shift\n  \
         [[ -o aliases ]] && BX_DEFER_ALIASES=1\n  unsetopt aliases\n  \
         {\n    case $BX_DEFER_LOAD in\n",
    );
    for (at, body) in (1..).zip(&bodies) {
        out.push_str(&format!("(e{at})\n{body};;\n"));
    }
    out.push_str(
        "    esac\n  } always {\n    [[ -n $BX_DEFER_ALIASES ]] && setopt aliases\n  }\n  \
         return 0\n}\n",
    );
    out.push_str(RUNNER_QUEUE);
    for at in 1..=bodies.len() {
        out.push_str(&format!(" e{at}"));
    }
    out.push_str(")\n");
    out.push_str(RUNNER);
    out
}

/// What opens the line naming every entry still to load. `+x` keeps it out of
/// the environment even under `allexport`.
const RUNNER_QUEUE: &str = "typeset -ga +x BX_DEFERRED\nBX_DEFERRED=(";

#[cfg(test)]
mod tests;
