//! The generated interactive shell file, assembled in a fixed load order.
//!
//! Everything bx generates for an interactive shell lands in one file, and the
//! order its parts load in is bx's to decide, never the order the code that
//! produced them happened to run in. That order is the eleven [`Phase`]s, each
//! a named section of the file:
//!
//! | phase           | holds                                                       |
//! |-----------------|-------------------------------------------------------------|
//! | `env`           | environment variables                                       |
//! | `path`          | `PATH` edits                                                |
//! | `activations`   | tool activations that put a tool on `PATH` or `fpath`       |
//! | `completion`    | the completion system's own setup                           |
//! | `completions`   | tool integrations that register a completion or a widget    |
//! | `plugins`       | plugins, each sourced only once it is readable              |
//! | `aliases`       | aliases                                                     |
//! | `functions`     | functions, and the hooks they register                      |
//! | `keybindings`   | keybindings                                                 |
//! | `options`       | shell options and history settings                          |
//! | `terminal`      | the one plugin that must load after everything else         |
//!
//! The completion system is set up after `PATH` and every activation — which
//! is what puts a tool's completion functions on `fpath` — and before the first
//! phase that can register a completion, which is what it needs to work at
//! all. The terminal slot is the one place order is a claim rather than a
//! convention: a plugin such as a syntax highlighter wraps every widget defined
//! before it, so it works only when nothing loads after it, and two plugins
//! that each need that cannot both have it. [`Assembly`] therefore holds at
//! most one terminal claimant and refuses a second, naming both.
//!
//! # Determinism
//!
//! [`Assembly::render`] emits the phases in [`Phase::ALL`]'s order whatever
//! order the contributions arrived in, and within one phase in the order they
//! were contributed — which is each contributor's declaration order, itself a
//! function of the merged configuration. A phase nobody contributed to emits
//! nothing, not even its heading. The bytes are a function of the
//! contributions alone: no timestamp, no map iteration order.
//!
//! # Invariant 2
//!
//! Invariant 2 is about relocation: nothing bx writes may move a tool's config,
//! data or cache outside a root the configuration declares. How each phase is
//! held to it depends on who wrote its bytes.
//!
//! The `env` and `path` phases hold bx's own environment assignments, and what
//! lands in them must be an environment fragment the plan judges through
//! [`crate::env_guard`]. The `activations` and `completions` phases hold a
//! tool's cached activation output, judged as the next paragraph says. Every
//! other phase is generated shell content that is not an environment fragment,
//! and the bx-derived content in it must carry no assignment at all. A
//! declared function's body is a template the user wrote. bx only substitutes
//! declared values into it and does not judge it, because the invariant
//! governs what bx itself emits or relocates. The scaffolding this module adds
//! — the header and one comment per phase — sets nothing, and the plugin lines
//! [`plugin`] renders only test a file and source it; the tests below establish
//! both of the bytes actually emitted. The alias lines [`alias`] renders define
//! an alias and nothing else, and its tests run them in zsh to establish that
//! too. The `functions` phase [`function`] renders defines functions and
//! appends to zsh's hook arrays — shell arrays zsh cannot export, which name
//! what runs at a hook and relocate nothing — and its tests run it in zsh to
//! establish that those arrays are the only parameters it changes. The
//! `keybindings` phase [`keybindings`] renders is `bindkey` lines, some guarded
//! by a test of zsh's `$terminfo`, and its tests run it in zsh to establish
//! that it changes no parameter. The `options` phase holds the declared `[history]` in zsh's names
//! ([`crate::config::history`]): `HISTFILE`, `HISTSIZE` and `SAVEHIST`, which
//! zsh reads for itself, a `typeset -g +x` line that keeps them unexported
//! even when a parent exported them, and `setopt` lines. The history
//! file is judged by the plan against bx's own directories, and that module's
//! tests run the phase in zsh to establish that those three are the only
//! parameters it changes and that it exports nothing. A declared optional
//! source [`source`] renders is the same guarded line a plugin is, in
//! whichever phase between `activations` and `options` it names — never
//! `env`, `path`, `completion` or the terminal slot — and its tests hold it to
//! a test and a `source` word for word.
//!
//! A tool's activation output assigns variables of its own — `MISE_SHELL`,
//! `STARSHIP_SHELL`, a function's locals, ZLE's `BUFFER` — and none of those
//! moves a file, so it is held to the relocation rule rather than to "no
//! assignment": [`activation::relocations`] searches the whole output for
//! every name [`crate::env_guard::is_relocating`] knows, judges each
//! occurrence in an assigning position through [`crate::env_guard::check`]
//! when its value is a readable literal, and refuses it when it is not, and
//! [`activation::plan`] writes none of an output with a refusal. Every other
//! line passes untouched. bx's own bytes there set nothing: in zsh's file
//! the guarded line a plugin is, sourcing the activation's own file
//! ([`activation::file`]), which holds the output byte for byte beside the
//! `.zwc` zsh compiled from it; in bash's one `eval` of a single-quoted
//! literal holding the output. What the
//! output's code runs later — `eval "$(mise hook-env)"` — is the tool's own
//! behaviour at runtime, outside what bx emits.
//!
//! # bash
//!
//! bash gets its own file from the same [`Assembly`] and the same
//! declarations: the variables, the `[path]` entries, the activations' bash output, the sources,
//! the aliases, the functions and the history and shell options, each in
//! bash's words, sourced from a fixed region in `~/.bashrc`; and the
//! keybindings go to `~/.inputrc`. A declaration reaches every shell unless
//! its `shells` ([`Shells`]) keeps it to some, and each shell's file's plan
//! row names what does not reach it ([`omitted`]). What bash cannot read in
//! zsh's words stays zsh's: plugins, the completion system's setup and hook
//! registrations. [`bash`] holds both files, and the tests there
//! run the file in bash to hold it to Invariant 2.
//!
//! # Deferred entries
//!
//! A source, an activation or a plugin marked `defer = true` leaves its phase
//! in zsh's file for a section after the last one, which loads it once the
//! first prompt is up ([`defer`]). That changes when a tool's cached output
//! runs, never what it runs, and bx's own lines there start no process.
//!
//! # Activations
//!
//! A tool's own shell integration — `brew shellenv`, `mise activate zsh`,
//! `starship init {shell}` — is run by [`activation::plan`] rather than at
//! every shell start, once per shell it has a command for, trusted once two
//! runs agree, and cached against the content of the tool's binary, so the
//! `activations` and `completions` phases hold text — in zsh's file a line
//! sourcing a file of the output's own, which zsh loads from the wordcode
//! the plan had it compile — and bx's own lines in them start no process.
//! There is no form that runs a tool's init at shell
//! start. The cached output is invariant 6's one exception: it is sourced
//! exactly as the tool printed it, so what it runs still runs at every start,
//! as it would under `eval "$(tool init)"` (starship's
//! `PROMPT2="$(starship prompt --continuation)"` starts starship once), and
//! the bench always runs it: the 5 ms budget counts it on Linux, and on macOS
//! the bench reports its cost apart and gates bx's own share.

pub mod activation;
pub mod alias;
pub mod bash;
pub mod defer;
pub mod function;
pub mod keybindings;
pub mod placement;
pub mod plugin;
pub mod source;
pub mod update_prompt;
pub mod zsh;

use crate::config::resolution::{BlockedEntry, Resolution};
use crate::config::target::Gen;

impl Gen {
    /// The body this generator produces.
    ///
    /// `decide` answers whether a tool a `when = "has:TOOL"` names is usable
    /// on this machine, and what the machine's facts are: the one input
    /// besides the target itself, asked while `plan` and `apply` decide,
    /// never by the generated shell.
    ///
    /// Bytes, not text, because a zsh activation's `.zwc` is zsh's wordcode;
    /// every other generator's bytes are the text it renders.
    #[must_use]
    pub fn render(&self, decide: &dyn crate::config::when::Decide) -> Vec<u8> {
        match self {
            Self::Env(fragment) => fragment.render(decide).into_bytes(),
            Self::LaunchAgent(agent) => agent.render(decide).into_bytes(),
            Self::Source(fragment) => crate::config::env::source_line(fragment).into_bytes(),
            Self::Profile(file) => bash::profile_line(file).into_bytes(),
            Self::Interactive(file) => file.render(decide).into_bytes(),
            Self::Bash(file) => file.render(decide).into_bytes(),
            Self::Inputrc(keybindings) => bash::render_inputrc(keybindings).into_bytes(),
            Self::Activation(output) => output.clone().into_bytes(),
            Self::Wordcode(wordcode) => wordcode.clone(),
        }
    }

    /// [`Gen::render`] read as the text every generator but the wordcode
    /// renders, for the tests that compare it with text.
    #[cfg(test)]
    #[must_use]
    pub fn text(&self, decide: &dyn crate::config::when::Decide) -> String {
        String::from_utf8(self.render(decide)).expect("a text generator renders text")
    }

    /// What the generator's plan row says beside its bytes: for zsh's and
    /// bash's interactive files, the functions and sources held back from it,
    /// each with what would release it, and the declarations that do not
    /// reach that shell. `None` for every other generator, and for an
    /// interactive file with nothing to say.
    #[must_use]
    pub fn note(&self) -> Option<String> {
        match self {
            Self::Interactive(file) => file.note(),
            Self::Bash(file) => file.note(),
            Self::Env(_)
            | Self::LaunchAgent(_)
            | Self::Source(_)
            | Self::Profile(_)
            | Self::Inputrc(_)
            | Self::Activation(_)
            | Self::Wordcode(_) => None,
        }
    }
}

/// The lines that close an interactive file holding a plugin or a source line:
/// a comment, and a command that sets nothing and returns 0. The comment's
/// words predate declared sources and are kept, so a file written before them
/// is not rewritten for a comment.
pub(crate) const SETTLE: &str = "\n# bx: done, whichever plugins were found\ntrue\n";

/// The entries of `resolutions` that are held back, in their order: what an
/// interactive file's note names.
fn held<T>(resolutions: &[Resolution<T>]) -> Vec<&BlockedEntry> {
    resolutions
        .iter()
        .filter_map(|resolution| match resolution {
            Resolution::Blocked(entry) => Some(entry),
            Resolution::Ready(_) => None,
        })
        .collect()
}

/// `text` as one single-quoted shell word that means exactly `text`, whatever
/// it holds: an alias body, or a tool's cached activation output.
///
/// Each `'` becomes `'\''`; nothing else is touched, because nothing else has
/// a meaning inside single quotes.
#[must_use]
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Running generated shell text in a real shell, for the submodules' tests.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};

    /// The variable that excuses a machine from supplying the programs the
    /// tests run generated shell text in, and hold the environment guard to.
    ///
    /// Differential agreement with real bash, zsh, bun and uv is the guard's
    /// strongest evidence, and a check that quietly asserts nothing is worse
    /// than no check at all. Skipping therefore has to be asked for by name,
    /// from outside the suite, and every other run fails instead.
    pub(crate) const WITHOUT_SHELLS: &str = "BX_TEST_WITHOUT_SHELLS";

    /// The variable every continuous-integration runner sets.
    const ON_A_RUNNER: &str = "CI";

    /// Whether an excuse that was `asked` for is honoured on a machine that
    /// `is_ci` says is a continuous-integration runner.
    ///
    /// **A runner may not excuse itself**, and that is decided here rather
    /// than in a workflow file. A CI step asserting the variable were unset
    /// would bind this repository's own workflow and nothing else, and the
    /// edit that set the variable could drop the step in the same breath.
    /// Here, a runner that asks fails the suite it is running — whatever the
    /// workflow says, and on any runner, not only this repository's.
    ///
    /// This is not hypothetical: the uv check landed with no job installing
    /// uv, and both test jobs failed. Had either carried [`WITHOUT_SHELLS`],
    /// they would have passed with the differential sweeps never run.
    fn excuse_honoured(asked: bool, is_ci: bool) -> bool {
        assert!(
            !(asked && is_ci),
            "{WITHOUT_SHELLS} is set and so is {ON_A_RUNNER}: a runner may not \
             excuse itself from the differential checks, which are this \
             module's strongest evidence. Install the missing program on the \
             runner instead."
        );
        asked
    }

    /// Whether this machine has been excused from supplying the programs.
    pub(crate) fn shells_are_excused() -> bool {
        excuse_honoured(
            std::env::var_os(WITHOUT_SHELLS).is_some(),
            std::env::var_os(ON_A_RUNNER).is_some(),
        )
    }

    /// The installed program `program` resolves to, seen through any
    /// version-manager shim, which could not find its tool in the cleared
    /// environment the checks run it in; a shim that cannot be resolved fails.
    ///
    /// A program that is not installed fails the check it would have run,
    /// unless [`WITHOUT_SHELLS`] excuses this machine — which, per
    /// [`excuse_honoured`], no runner may be. An excused skip is announced
    /// through the stderr handle rather than `eprintln!`: libtest captures the
    /// print macros and discards the capture for a test that passes, so a
    /// macro would tell nobody.
    pub(crate) fn installed(program: &str) -> Option<PathBuf> {
        if let Some(path) =
            crate::detect::locate_real_in_env(program).unwrap_or_else(|shim| panic!("{shim}"))
        {
            return Some(path);
        }
        assert!(
            shells_are_excused(),
            "{program} is not installed, so every check held against it would assert \
             nothing — install it, or set {WITHOUT_SHELLS} to skip those checks on purpose"
        );
        use std::io::Write as _;
        let _ = writeln!(
            std::io::stderr(),
            "skipping the {program} checks: {WITHOUT_SHELLS} is set"
        );
        None
    }

    #[test]
    fn a_runner_may_not_excuse_itself_from_the_differential_checks() {
        // Off a runner the excuse is honoured, and it is never invented.
        assert!(excuse_honoured(true, false));
        assert!(!excuse_honoured(false, false));
        assert!(!excuse_honoured(false, true));
    }

    #[test]
    #[should_panic(expected = "a runner may not excuse itself")]
    fn a_runner_that_asks_to_be_excused_fails_instead() {
        excuse_honoured(true, true);
    }

    /// Run `script` in `shell` with `flags` and an empty environment, and
    /// return what it printed.
    ///
    /// The script is a file rather than `-c`, because zsh parses a `-c`
    /// string whole, before any `alias` in it has run, and a startup file is
    /// read the way a script file is: each line parsed once the ones before
    /// it have run.
    pub(crate) fn run(shell: &Path, flags: &[&str], script: &str) -> Vec<u8> {
        let scratch = tempfile::tempdir().expect("a scratch directory");
        let file = scratch.path().join("script");
        std::fs::write(&file, script).expect("the script is written");
        let output = std::process::Command::new(shell)
            .args(flags)
            .arg(&file)
            .current_dir(scratch.path())
            .env_clear()
            .env("HOME", scratch.path())
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .output()
            .expect("an installed shell runs");
        assert!(output.status.success(), "{script}: {output:?}");
        output.stdout
    }
}

/// The shell vocabulary a declaration is written in, which this module reads.
/// Declared in [`crate::config::shells`] and named here too, where every
/// renderer already looks for it.
pub use crate::config::shells::{Phase, Shell, Shells};

/// The note `shell`'s generated file's plan row carries for the enabled
/// declarations of `merged` that do not reach it, or `None` when every one
/// does.
///
/// It names every `[[env]]` a shell could read, `[path]` entry,
/// `[[function]]`, `[[source]]` and `[[activation]]` whose `shells` leaves
/// `shell` out, then every
/// activation that reaches `shell` but declares no command for it and so is
/// not rendered there. Decided from the declarations alone, so the note is
/// the same on every machine.
#[must_use]
pub fn omitted(shell: Shell, merged: &crate::config::Config) -> Option<String> {
    let kept_out = |shells: Shells| !shells.includes(shell);
    let mut names: Vec<String> = Vec::new();
    names.extend(
        merged
            .envs
            .iter()
            .filter(|e| {
                e.enabled && e.kind != crate::config::env::EnvKind::Gui && kept_out(e.shells)
            })
            .map(|e| format!("env `{}`", e.name)),
    );
    names.extend(
        merged
            .path
            .iter()
            .filter(|entry| entry.enabled && kept_out(entry.shells))
            .map(|entry| format!("path `{}`", entry.dir)),
    );
    names.extend(
        merged
            .functions
            .iter()
            .filter(|f| f.enabled && kept_out(f.shells))
            .map(|f| format!("function `{}`", f.name)),
    );
    names.extend(
        merged
            .sources
            .iter()
            .filter(|s| s.enabled && kept_out(s.shells))
            .map(|s| format!("source `{}`", s.name)),
    );
    names.extend(
        merged
            .activations
            .iter()
            .filter(|a| a.enabled && kept_out(a.shells))
            .map(|a| format!("activation `{}`", a.name)),
    );
    let mut notes = Vec::new();
    if !names.is_empty() {
        notes.push(format!("not in {}: {}", shell.name(), names.join(", ")));
    }
    notes.extend(
        merged
            .activations
            .iter()
            .filter(|a| a.enabled && !kept_out(a.shells) && a.command_for(shell).is_none())
            .map(|a| {
                format!(
                    "activation `{}` declares no {} command, so it is not run for {}",
                    a.name,
                    shell.name(),
                    shell.name()
                )
            }),
    );
    (!notes.is_empty()).then(|| notes.join("; "))
}

/// Why a contribution cannot be assembled.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A second contribution claims the single terminal slot.
    #[error(
        "`{second}` claims the terminal slot, which `{first}` already holds; \
         only one thing can load after everything else"
    )]
    TerminalClaimed {
        /// The contribution that holds the slot.
        first: String,
        /// The one refused.
        second: String,
    },
}

/// The line every assembled file opens with. Fixed, so the file's bytes are a
/// function of its contributions alone.
const HEADER: &str = "# Generated by bx. Edit the config repo, not this file.\n";

/// The comment that opens a phase's section.
fn heading(phase: Phase) -> String {
    format!("\n# bx phase: {}\n", phase.name())
}

/// One contribution: who made it, and the shell text it adds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Contribution {
    /// Who contributed it, for messages.
    owner: String,
    /// The text, each line ending in a newline.
    body: String,
}

/// The generated interactive shell file, collected phase by phase.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Assembly {
    /// Each phase's contributions, in contribution order, indexed by the
    /// phase's position in [`Phase::ALL`].
    phases: [Vec<Contribution>; 11],
    /// The contributions loaded once the first prompt is up, indexed the same
    /// way ([`defer`]).
    deferred: [Vec<Contribution>; 11],
}

impl Assembly {
    /// An assembly nothing has contributed to.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `body` to `phase`, on behalf of `owner`.
    ///
    /// A `body` that does not end in a newline gets one, so one contribution
    /// can never run into the next.
    ///
    /// # Errors
    ///
    /// [`Error::TerminalClaimed`] when `phase` is [`Phase::Terminal`] and
    /// something already holds it. The assembly is left as it was.
    pub fn contribute(
        &mut self,
        phase: Phase,
        owner: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<(), Error> {
        self.contribute_when(false, phase, owner, body)
    }

    /// [`Assembly::contribute`], loaded once the first prompt is up when
    /// `defer` ([`defer`]): after everything that is not deferred, in the same
    /// phase order. The terminal slot is one slot, deferred or not.
    ///
    /// # Errors
    ///
    /// As [`Assembly::contribute`].
    pub fn contribute_when(
        &mut self,
        defer: bool,
        phase: Phase,
        owner: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<(), Error> {
        let owner = owner.into();
        let at = phase as usize;
        if phase == Phase::Terminal
            && let Some(first) = self.phases[at].first().or(self.deferred[at].first())
        {
            return Err(Error::TerminalClaimed {
                first: first.owner.clone(),
                second: owner,
            });
        }
        let mut body = body.into();
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        let slot = if defer {
            &mut self.deferred[at]
        } else {
            &mut self.phases[at]
        };
        slot.push(Contribution { owner, body });
        Ok(())
    }

    /// Whether nothing with any content has been contributed.
    #[cfg(test)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        let mut all = self.phases.iter().chain(&self.deferred).flatten();
        all.all(|c| c.body.is_empty())
    }

    /// The file's bytes: the header, then each phase that holds content, in
    /// [`Phase::ALL`]'s order, under its heading, then what loads once the
    /// first prompt is up.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::from(HEADER);
        for phase in Phase::ALL {
            let contributions = &self.phases[phase as usize];
            if contributions.iter().all(|c| c.body.is_empty()) {
                continue;
            }
            out.push_str(&heading(phase));
            for contribution in contributions {
                out.push_str(&contribution.body);
            }
        }
        let deferred = Phase::ALL
            .iter()
            .flat_map(|phase| &self.deferred[*phase as usize]);
        out.push_str(&defer::render(deferred.map(|c| c.body.as_str())));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every contribution below, one per phase, in load order.
    fn one_per_phase() -> Vec<(Phase, String, String)> {
        Phase::ALL
            .iter()
            .map(|&phase| {
                (
                    phase,
                    format!("{}-owner", phase.name()),
                    format!(": {}\n", phase.name()),
                )
            })
            .collect()
    }

    fn assemble(contributions: &[(Phase, String, String)]) -> String {
        let mut assembly = Assembly::new();
        for (phase, owner, body) in contributions {
            assembly
                .contribute(*phase, owner.clone(), body.clone())
                .expect("one terminal claimant");
        }
        assembly.render()
    }

    #[test]
    fn the_file_is_assembled_in_phase_order_whatever_order_it_was_contributed_in() {
        let ordered = one_per_phase();
        let expected = assemble(&ordered);
        let mut at = 0;
        for phase in Phase::ALL {
            let heading = heading(phase);
            let found = expected[at..].find(&heading).expect("heading present") + at;
            let body = format!("{}: {}\n", heading, phase.name());
            assert_eq!(&expected[found..found + body.len()], body, "{phase:?}");
            at = found + body.len();
        }
        assert!(expected.starts_with(HEADER));

        // Reversed, and every rotation: the same bytes each time.
        let mut reversed = ordered.clone();
        reversed.reverse();
        assert_eq!(assemble(&reversed), expected);
        for shift in 1..ordered.len() {
            let mut rotated = ordered.clone();
            rotated.rotate_left(shift);
            assert_eq!(assemble(&rotated), expected, "rotated by {shift}");
        }
    }

    #[test]
    fn within_a_phase_contributions_keep_their_order() {
        let mut assembly = Assembly::new();
        assembly
            .contribute(Phase::Aliases, "b", "alias b=x\n")
            .unwrap();
        assembly
            .contribute(Phase::Env, "e", "export E=1\n")
            .unwrap();
        assembly
            .contribute(Phase::Aliases, "a", "alias a=y")
            .unwrap();
        assert_eq!(
            assembly.render(),
            format!(
                "{HEADER}\n# bx phase: env\nexport E=1\n\
                 \n# bx phase: aliases\nalias b=x\nalias a=y\n"
            )
        );
    }

    #[test]
    fn a_phase_with_no_content_emits_nothing() {
        let mut assembly = Assembly::new();
        assert!(assembly.is_empty());
        assert_eq!(assembly.render(), HEADER);
        assembly.contribute(Phase::Options, "o", "").unwrap();
        assert!(assembly.is_empty());
        assert_eq!(assembly.render(), HEADER);
        assembly
            .contribute(Phase::Options, "p", "setopt autocd\n")
            .unwrap();
        assert!(!assembly.is_empty());
        assert_eq!(
            assembly.render(),
            format!("{HEADER}\n# bx phase: options\nsetopt autocd\n")
        );
    }

    #[test]
    fn a_second_terminal_claimant_is_refused_naming_both() {
        let mut assembly = Assembly::new();
        assembly
            .contribute(Phase::Terminal, "zsh-syntax-highlighting", "source a\n")
            .unwrap();
        let before = assembly.clone();
        let err = assembly
            .contribute(Phase::Terminal, "fast-syntax-highlighting", "source b\n")
            .expect_err("the slot is taken");
        assert_eq!(
            err,
            Error::TerminalClaimed {
                first: "zsh-syntax-highlighting".to_string(),
                second: "fast-syntax-highlighting".to_string(),
            }
        );
        let message = err.to_string();
        assert!(message.contains("`zsh-syntax-highlighting`"), "{message}");
        assert!(message.contains("`fast-syntax-highlighting`"), "{message}");
        assert_eq!(assembly, before, "a refused claim changes nothing");
        // Every other phase takes any number of contributions.
        for phase in Phase::ALL.into_iter().filter(|p| *p != Phase::Terminal) {
            assembly.contribute(phase, "x", ": x\n").unwrap();
            assembly.contribute(phase, "y", ": y\n").unwrap();
        }
    }

    #[test]
    fn two_renders_of_the_same_contributions_are_byte_identical() {
        let contributions = one_per_phase();
        assert_eq!(assemble(&contributions), assemble(&contributions));
    }

    #[test]
    fn the_scaffolding_sets_nothing() {
        // Invariant 2: generated shell content that is not an environment
        // fragment carries no assignment. The header and each heading are the
        // bytes this module adds on its own; each is a comment or a blank.
        let scaffolding = Phase::ALL.iter().fold(HEADER.to_string(), |mut out, p| {
            out.push_str(&heading(*p));
            out
        });
        for line in scaffolding.lines() {
            assert!(line.is_empty() || line.starts_with("# "), "{line:?}");
        }
    }
}
