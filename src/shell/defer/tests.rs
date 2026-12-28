//! The deferred section, run in a real zsh on a real terminal: `zsh/zpty`
//! holds the terminal, so the tests need nothing zsh does not ship.

use std::path::Path;
use std::process::{Command, Stdio};

use super::*;
use crate::shell::testing::installed;

/// Run `driver` in a `zsh -f` whose home holds `files`, and return what it
/// printed. `start` in it starts an interactive zsh reading that home's
/// `.zshrc` on a terminal of its own, `keys` types a line there, and `seen`
/// waits for a line in the home's `log`.
fn on_a_terminal(zsh: &Path, files: &[(&str, &str)], driver: &str) -> String {
    let home = tempfile::tempdir().expect("a scratch home");
    for (name, text) in files {
        std::fs::write(home.path().join(name), text).expect("a home file is written");
    }
    let prelude = r#"
zmodload zsh/zpty zsh/zselect
start() { zpty -b shell "TERM=vt100 ${(q)ZSH} -d -i" }
keys() { zpty -w shell "$1" }
seen() {
  local i out
  for i in {1..1500}
  do
    while zpty -r -t shell out; do :; done
    [[ -r $HOME/log && $'\n'"$(<$HOME/log)"$'\n' == *$'\n'"$1"$'\n'* ]] && return 0
    zselect -t 2
  done
  print -r -- "never logged: $1"
  [[ -r $HOME/log ]] && print -r -- "$(<$HOME/log)"
  exit 3
}
"#;
    let output = Command::new(zsh)
        .args(["-f", "-c", &format!("{prelude}{driver}")])
        .current_dir(home.path())
        .env_clear()
        .env("HOME", home.path())
        .env("ZSH", zsh)
        .env("PATH", "/nonexistent")
        .stdin(Stdio::null())
        .output()
        .expect("an installed zsh runs");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{printed}\n{output:?}");
    printed
}

/// A body logging `word`.
fn logs(word: &str) -> String {
    format!("print -r -- {word} >>$HOME/log\n")
}

/// The bodies of `texts` as one deferred section.
fn section(texts: &[String]) -> String {
    render(texts.iter().map(String::as_str))
}

#[test]
fn nothing_deferred_renders_nothing() {
    assert_eq!(render([]), "");
    assert_eq!(render(["", ""]), "");
    let one = render(["", ": a\n"]);
    assert!(one.contains("(e1)\n: a\n;;\n"), "{one}");
    assert!(one.contains("BX_DEFERRED=( e1)\n"), "{one}");
    assert!(!one.contains("e2"), "{one}");
}

#[test]
fn entries_load_in_order_after_the_first_prompt_with_the_hooks_they_add() {
    let Some(zsh) = installed("zsh") else { return };
    // An entry's code is in a file, as every declared entry's is, so it is
    // parsed as it loads and an alias defined by then could reach into it.
    let line = |name: &str| format!("[[ -r ~/{name} ]] && source ~/{name}\n");
    let rc = [
        "precmd() { print prompt >>$HOME/log }\nalias print='print aliased'\n".to_string(),
        section(&[line("one"), line("missing"), line("two")]),
        "\\print rc >>$HOME/log\n".to_string(),
    ]
    .concat();
    let one = logs("one") + "late_hook() { print hook >>$HOME/log }\n";
    // An option an entry sets stays set, and its hook runs once now.
    let two = logs("two") + "setopt extendedglob\nprecmd_functions+=(late_hook)\n";
    let printed = on_a_terminal(
        &zsh,
        &[(".zshrc", &rc), ("one", &one), ("two", &two)],
        r#"start; seen hook
print -r -- ${(f)"$(<$HOME/log)"}
keys '\print -r -- "after $options[extendedglob] $options[aliases] ${BX_DEFER_FD-closed} ${#BX_DEFERRED} ${preexec_functions[(Ie)__bx_defer_rest]}" >>$HOME/log'
seen 'after on on closed 0 0'
print ok"#,
    );
    // `two` logs `print`, not the alias; the alias is back once it loaded.
    assert_eq!(printed, "rc prompt one two hook\nok\n");
}

#[test]
fn a_command_typed_at_once_runs_after_every_entry_has_loaded() {
    let Some(zsh) = installed("zsh") else { return };
    // The first entry is still loading when the line is typed, so the rest are
    // loaded by the command rather than by the wait for a key.
    let rc = section(&[
        logs("one") + "zmodload zsh/zselect; zselect -t 60\n",
        logs("two"),
        logs("three")
            + "late() { print -r -- late >>$HOME/log }\n\
               ran() { print -r -- \"ran $1\" >>$HOME/log }\npreexec_functions+=(ran)\n",
    ]);
    let printed = on_a_terminal(
        &zsh,
        &[(".zshrc", &rc)],
        "start; seen one; keys late; seen late; print -r -- ${(f)\"$(<$HOME/log)\"}",
    );
    assert_eq!(printed, "one two three ran late late\n");
}

#[test]
fn a_shell_with_no_prompt_loads_everything_in_place() {
    let Some(zsh) = installed("zsh") else { return };
    let rc = section(&[logs("one") + "x=1\n", logs("two")]) + &logs("rc");
    let printed = on_a_terminal(
        &zsh,
        &[(".zshrc", &rc)],
        r#"
# Not a terminal, then a terminal whose zsh runs one command.
print 'print -r -- "in $x"' | $ZSH -d -i 2>/dev/null
zpty -b shell "TERM=vt100 ${(q)ZSH} -d -i -c 'print -r -- \"in \$x\" >>\$HOME/log'"
seen 'in 1'
print -r -- ${(f)"$(<$HOME/log)"}"#,
    );
    assert!(printed.contains("in 1\n"), "{printed}");
    assert!(
        printed.ends_with("one two rc one two rc in 1\n"),
        "{printed}"
    );
}

/// Writes every part of the shell's state a tool's activation changes to the
/// file named by its argument.
const STATE: &str = r#"
state() {
  zmodload zsh/parameter
  local k m
  {
    print -r -- "== functions"
    for k in ${(ok)functions}; do
      [[ $k == (state|*__bx_defer*) ]] || print -r -- "$k $functions[$k]"
    done
    print -r -- "== aliases"; alias -L
    print -r -- "== widgets"
    for k in ${(ok)widgets}; do [[ $k == __bx_defer* ]] || print -r -- "$k $widgets[$k]"; done
    for m in ${(ok)keymaps}; do print -r -- "== keys $m"; bindkey -M $m; done
    print -r -- "== options"
    for k in ${(ok)options}; do print -r -- "$k $options[$k]"; done
    print -r -- "== hooks"
    print -rl -- precmd $precmd_functions preexec $preexec_functions chpwd $chpwd_functions
    print -r -- "== parameters"
    for k in ${(ok)parameters}; do
      [[ $k == (BX_DEFER*|_|k|m|[0-9]*|STARSHIP_SESSION_KEY|RANDOM|SECONDS|EPOCH*|epochtime) ]] \
        || print -r -- "$k $parameters[$k]"
    done
  } >$HOME/state
  print -r -- stated >>$HOME/log
}
"#;

#[test]
fn the_real_tools_leave_the_same_shell_deferred_or_not() {
    let Some(zsh) = installed("zsh") else { return };
    let outputs = [
        "autoload -Uz compinit && compinit -D -u\n",
        include_str!("../../../tests/fixtures/activation/mise-activate-zsh.zsh"),
        include_str!("../../../tests/fixtures/activation/starship-init-zsh.zsh"),
        include_str!("../../../tests/fixtures/activation/zoxide-init-zsh.zsh"),
        include_str!("../../../tests/fixtures/activation/fzf-zsh.zsh"),
        include_str!("../../../tests/fixtures/activation/uv-completion-zsh.zsh"),
    ];
    let names = [
        "compinit.zsh",
        "mise.zsh",
        "starship.zsh",
        "zoxide.zsh",
        "fzf.zsh",
        "uv.zsh",
    ];
    let loaded: Vec<String> = names
        .iter()
        .map(|name| format!("[[ -r ~/{name} ]] && source ~/{name}\n"))
        .collect();
    // Aliases a tool's code would break on, were they expanded into it.
    let aliases = "alias command='false' autoload='false' cd='false'\n";
    let state = |rc: String| {
        let mut files: Vec<(&str, &str)> = names.into_iter().zip(outputs).collect();
        files.push((".zshrc", &rc));
        on_a_terminal(
            &zsh,
            &files,
            "start; seen ready; keys state; seen stated; print -r -- \"$(<$HOME/state)\"",
        )
    };
    let ready = "ready() { print -r -- ready >>$HOME/log }\n";
    let in_place = state(format!(
        "{STATE}{ready}{}{aliases}precmd_functions+=(ready)\n",
        loaded.concat()
    ));
    let mut last = loaded.clone();
    last.push("ready\n".to_string());
    // The hook the other shell registers, so the two differ in nothing else.
    last.push("precmd_functions+=(ready)\n".to_string());
    let deferred = state(format!("{STATE}{ready}{aliases}{}", section(&last)));
    assert!(in_place.contains("_mise_hook_precmd"), "{in_place}");
    assert!(in_place.contains("fzf-history-widget"), "{in_place}");
    let (a, b): (Vec<&str>, Vec<&str>) = (in_place.lines().collect(), deferred.lines().collect());
    let only = |these: &[&str], those: &[&str]| -> Vec<String> {
        these
            .iter()
            .filter(|line| !those.contains(line))
            .take(20)
            .map(|line| line.chars().take(200).collect())
            .collect()
    };
    let (lost, gained) = (only(&a, &b), only(&b, &a));
    assert!(
        lost.is_empty() && gained.is_empty(),
        "only in place: {lost:#?}\nonly deferred: {gained:#?}"
    );
}
