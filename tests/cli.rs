//! The binary's surface for `bx`, `bx status`, `bx init`, `bx plan`, `bx apply`, `bx sync`,
//! `bx update`, `bx add`, `bx rm` and `bx self-upgrade`:
//! exit codes, what reaches standard output, and what is written.
//!
//! Every invocation gets its home per command, from a guarded tempdir; nothing
//! here sets a variable in this process.

mod common;

use std::path::Path;
use std::process::Output;

use assert_cmd::Command;
use bx::testing::guarded_home;
use common::chmod;

/// The variables of this process a `bx` it starts inherits beyond the
/// coverage profile [`common::isolated`] passes on; every other one is
/// cleared, so a `CI`, `BX_LOG` or `XDG_*` set where the suite runs cannot
/// reach what a test asserts. `PATH` finds git and the stubs a test puts on
/// it, and `TMPDIR` keeps scratch files where the suite's own go.
fn inherited() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    ["PATH", "TMPDIR"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name).map(|value| (name, value)))
}

/// The `bx` under test, with an environment of [`inherited`] alone.
fn bx_command() -> Command {
    let mut command = common::bx();
    command.envs(inherited());
    command
}

/// `bx` against `home`, with nothing else in the environment placing the repo
/// or the state directory, and standard input not a terminal.
fn bx(home: &Path, args: &[&str]) -> Output {
    bx_command()
        .args(args)
        .env("HOME", home)
        // Only `bx sync` runs git; this keeps the system's git configuration
        // out of what it sees.
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run bx")
}

fn seed(home: &Path, layer: &str) {
    let repo = home.join(".config/bx");
    std::fs::create_dir_all(&repo).expect("the config repo");
    std::fs::write(repo.join("bx.toml"), layer).expect("bx.toml");
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("UTF-8 stdout")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const A_TARGET: &str = "[[target]]\npath = \"~/.a\"\ncontent = \"a\\n\"\n";

/// What a row of [`every_outcome_reaches_the_process_as_its_exit_code`]
/// expects on standard output.
enum Out {
    Is(&'static str),
    StartsWith(&'static str),
    EndsWith(&'static str),
    Contains(&'static str),
}

#[test]
fn every_outcome_reaches_the_process_as_its_exit_code() {
    // The rows run in order over one home, each writing `layer` first where
    // it names one: 0 is converged, 2 pending and 1 an error, whatever the
    // command. `written` is whether `~/.a` holds the target's bytes after it.
    let home = guarded_home();
    for (layer, args, code, out, said, written) in [
        // No config repo yet.
        (None, &["plan"][..], 1, Out::Is(""), "run `bx init`", false),
        (None, &["status"], 1, Out::Is(""), "run `bx init`", false),
        // Bare `bx` is the help, read from nothing: no config repo needed.
        (
            None,
            &[],
            0,
            Out::Contains("\nUsage: bx [COMMAND]\n"),
            "",
            false,
        ),
        (
            Some(""),
            &["plan"],
            0,
            Out::Is("Plan: 0 to create, 0 to modify, 0 conflict, 0 blocked, 0 unchanged.\n"),
            "",
            false,
        ),
        (
            Some(A_TARGET),
            &["plan"],
            2,
            Out::StartsWith("  + ~/.a  (~/.config/bx/bx.toml:1)\n"),
            "",
            false,
        ),
        // `bx status` is `git status`'s form, with plan's exit codes; bare
        // `bx` is still the help.
        (
            None,
            &["status"],
            2,
            Out::Is(
                "Changes to apply:\n  (use \"bx apply\" to write them, \"bx plan\" to see the \
                 diffs)\n        create:   ~/.a\n",
            ),
            "",
            false,
        ),
        (
            None,
            &["status", "--short"],
            2,
            Out::Is("+ ~/.a\n"),
            "",
            false,
        ),
        (None, &[], 0, Out::StartsWith("An idempotent"), "", false),
        // No `--yes` and no terminal: the plan is shown and nothing written.
        (
            None,
            &["apply"],
            1,
            Out::StartsWith("  + ~/.a"),
            "rerun with --yes",
            false,
        ),
        (
            None,
            &["apply", "--yes"],
            0,
            Out::EndsWith("Applied 1 change(s).\n"),
            "",
            true,
        ),
        (
            None,
            &["plan"],
            0,
            Out::StartsWith("Plan: 0 to create, 0 to modify, 0 conflict, 0 blocked, "),
            "",
            true,
        ),
        (
            None,
            &["status"],
            0,
            Out::Is("nothing to apply, this machine matches the configuration\n"),
            "",
            true,
        ),
        (None, &["status", "-s"], 0, Out::Is(""), "", true),
    ] {
        if let Some(layer) = layer {
            seed(home.path(), layer);
        }
        let output = bx(home.path(), args);

        let (shown, err) = (stdout(&output), stderr(&output));
        assert_eq!(output.status.code(), Some(code), "{args:?}: {err}");
        let matched = match out {
            Out::Is(whole) => shown == whole,
            Out::StartsWith(start) => shown.starts_with(start),
            Out::EndsWith(end) => shown.ends_with(end),
            Out::Contains(part) => shown.contains(part),
        };
        assert!(matched, "{args:?}: {shown}");
        assert!(!shown.contains('\x1b'), "{args:?}: coloured into a pipe");
        assert!(err.contains(said), "{args:?}: {err}");
        // An error is its message, and nothing about bx's own source or how
        // to debug it.
        for noise in ["Location:", "src/main.rs", "RUST_BACKTRACE"] {
            assert!(!err.contains(noise), "{args:?}: {err}");
        }
        assert_eq!(
            std::fs::read(home.child(".a")).ok(),
            written.then(|| b"a\n".to_vec()),
            "{args:?}"
        );
    }
}

#[test]
fn decision_21_a_home_spelled_with_a_parent_component_is_refused_naming_home() {
    // P42R1-D6. A raw HOME that climbs out and back in failed every plan and
    // apply with an error about the target's path, never about HOME.
    let home = guarded_home();
    seed(home.path(), A_TARGET);
    let parent = home.path().parent().expect("the tempdir's parent");
    let spelled = parent
        .join("..")
        .join(parent.file_name().expect("the parent's name"))
        .join(home.path().file_name().expect("the home's name"));
    let before = snapshot(home.path());

    for args in [&["plan"][..], &["apply", "--yes"]] {
        let output = bx(&spelled, args);

        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(
            stderr(&output).contains("HOME has a `..` component"),
            "{}",
            stderr(&output)
        );
    }
    assert_eq!(
        snapshot(home.path()),
        before,
        "a refused HOME changed the home"
    );
}

/// `PATH_MAX`, which counts the terminating NUL: 4096 on Linux, 1024 on
/// macOS.
const PATH_MAX: usize = if cfg!(target_os = "linux") {
    4096
} else {
    1024
};

#[test]
fn apply_over_a_damaged_ledger_it_cannot_move_aside_exits_one_and_writes_nothing() {
    // `state::Error::CannotQuarantine`, from the state directory's r3 round:
    // the session's locked ledger read refuses a damaged ledger it cannot move
    // aside, so apply must stop with an error before anything is written.
    let home = guarded_home();
    seed(home.path(), A_TARGET);
    // A state directory 16 bytes short of `PATH_MAX`: `ledger.mpk` still fits
    // in it, and every name it could be moved aside to does not.
    const ROOT: usize = PATH_MAX - 16;
    let mut xdg_state = home.path().join("s").into_os_string();
    let xdg_len = ROOT - "/bx".len();
    while xdg_len - xdg_state.len() > 256 {
        xdg_state.push(format!("/{}", "d".repeat(200)));
    }
    xdg_state.push(format!("/{}", "b".repeat(xdg_len - xdg_state.len() - 1)));
    let state = Path::new(&xdg_state).join("bx");
    assert_eq!(state.as_os_str().len(), ROOT);
    std::fs::create_dir_all(&state).expect("the state directory");
    let ledger = state.join("ledger.mpk");
    std::fs::write(&ledger, b"not a ledger").expect("damage the ledger");

    let output = bx_command()
        .args(["apply", "--yes"])
        .env("HOME", home.path())
        .env("XDG_STATE_HOME", &xdg_state)
        .output()
        .expect("run bx");

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("could not move it aside"),
        "{}",
        stderr(&output)
    );
    assert_eq!(std::fs::read(&ledger).expect("kept"), b"not a ledger");
    assert!(!home.child(".a").exists(), "written over a refused ledger");
    assert!(!state.join("journal.mpk").exists(), "a session began");
}

/// What one path is: a directory, a file and its bytes, a link and what it
/// names, or anything else.
#[derive(Debug, PartialEq, Eq)]
enum Shape {
    Dir,
    File(Vec<u8>),
    Link(std::path::PathBuf),
    Other,
}

/// Every path under `root`, `root` itself included, with its shape and its
/// permission bits, in path order.
fn snapshot(root: &Path) -> Vec<(std::path::PathBuf, Shape, u32)> {
    use std::os::unix::fs::PermissionsExt as _;

    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let meta = std::fs::symlink_metadata(&path).expect("lstat");
        let kind = meta.file_type();
        let shape = if kind.is_dir() {
            for entry in std::fs::read_dir(&path).expect("read a directory") {
                stack.push(entry.expect("an entry").path());
            }
            Shape::Dir
        } else if kind.is_symlink() {
            Shape::Link(std::fs::read_link(&path).expect("readlink"))
        } else if kind.is_file() {
            Shape::File(std::fs::read(&path).expect("read a file"))
        } else {
            Shape::Other
        };
        found.push((path, shape, meta.permissions().mode() & 0o7777));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
fn plan_with_no_state_directory_creates_nothing() {
    let home = guarded_home();
    seed(home.path(), A_TARGET);
    let state = home.child(".local/state/bx");
    let before = snapshot(home.path());

    let output = bx(home.path(), &["plan"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(snapshot(home.path()), before, "plan changed the home");
    assert!(!state.exists(), "plan created the state directory");
    assert!(
        !home.child(".local").exists(),
        "plan created a parent of it"
    );
}

#[test]
fn plan_leaves_a_wide_state_directory_and_its_lock_file_exactly_as_they_are() {
    // Decision 8: `plan` asked the lock through `SharedLock::try_acquire`,
    // which tightened the state directory to 0700 and the lock file to 0600.
    let home = guarded_home();
    seed(home.path(), A_TARGET);
    let state = home.child(".local/state/bx");
    std::fs::create_dir_all(&state).expect("the state directory");
    chmod(&state, 0o755);
    std::fs::write(state.join("lock"), b"").expect("the lock file");
    chmod(&state.join("lock"), 0o644);
    let before = snapshot(home.path());

    let output = bx(home.path(), &["plan"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(snapshot(home.path()), before, "plan changed the home");
}

#[test]
fn plan_over_a_damaged_state_directory_elsewhere_changes_neither_it_nor_the_home() {
    // Every read `plan` makes of the state directory — the lock, the journal,
    // the ledger — against files a writing run would move aside or narrow.
    let home = guarded_home();
    let elsewhere = guarded_home();
    seed(home.path(), A_TARGET);
    let state = elsewhere.child("bx");
    std::fs::create_dir_all(&state).expect("the state directory");
    for (name, bytes) in [
        ("lock", &b"4242 bx\n"[..]),
        ("journal.mpk", b"not a journal"),
        ("ledger.mpk", b"not a ledger"),
        ("fingerprints.mpk", b"not fingerprints"),
    ] {
        std::fs::write(state.join(name), bytes).expect("a state file");
        chmod(&state.join(name), 0o644);
    }
    chmod(&state, 0o755);
    let before = (snapshot(home.path()), snapshot(elsewhere.path()));

    let output = bx_command()
        .arg("plan")
        .env("HOME", home.path())
        .env("XDG_STATE_HOME", elsewhere.path())
        .output()
        .expect("run bx");

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stdout(&output).starts_with("An interrupted bx session left a journal"),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        (snapshot(home.path()), snapshot(elsewhere.path())),
        before,
        "plan changed the home or the state directory"
    );
}

#[test]
fn plan_and_apply_name_an_unusable_parent_by_its_portable_path() {
    // Decision 9: the note was the observation's own text, which spells the
    // parent by its absolute path.
    let home = guarded_home();
    home.write(".x", "a file, not a directory\n");
    seed(
        home.path(),
        "[[target]]\npath = \"~/.x/y\"\ncontent = \"y\\n\"\n",
    );
    let row = "  ! ~/.x/y  (~/.config/bx/bx.toml:1) ~/.x is not a directory, so bx cannot write \
               a file inside it\n";
    let absolute = home.path().to_string_lossy().into_owned();

    for args in [&["plan"][..], &["apply", "--yes"]] {
        let output = bx(home.path(), args);

        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
        assert!(stdout(&output).starts_with(row), "{}", stdout(&output));
        assert!(!stdout(&output).contains(&absolute), "{}", stdout(&output));
    }
    assert_eq!(
        std::fs::read(home.child(".x")).expect("kept"),
        b"a file, not a directory\n"
    );
}

/// The layer the interrupted session in [`crashed`] was applying.
const CRASHED_LAYER: &str = "[[target]]\npath = \"~/.config/made/new.conf\"\ncontent = \"made\\n\"\n\
                             [[target]]\npath = \"~/.owned\"\ncontent = \"after\\n\"\n";

/// Leave `home` as an `apply` that died mid-session leaves it: bx owns
/// `~/.owned` holding `before`, and a session that created
/// `~/.config/made/new.conf` and rewrote `~/.owned` to `after` never finished.
fn crashed(home: &Path) {
    seed(
        home,
        "[[target]]\npath = \"~/.owned\"\ncontent = \"before\\n\"\n",
    );
    let seeded = bx(home, &["apply", "--yes"]);
    assert_eq!(seeded.status.code(), Some(0), "{}", stderr(&seeded));
    seed(home, CRASHED_LAYER);

    let state = bx::state::StateDir::resolve(home);
    let mut session =
        bx::journal::Session::open(&state, bx::journal::SessionKind::Apply, home, Vec::new())
            .expect("a session");
    for (rel, bytes) in [(".config/made/new.conf", "made\n"), (".owned", "after\n")] {
        let dest = home.join(rel);
        session
            .apply(bx::journal::Request {
                target: bx::paths::Portable::parse_in(&format!("~/{rel}"), home)
                    .expect("a portable target"),
                dest: dest.clone(),
                content: bx::journal::Content::Bytes {
                    bytes: bytes.as_bytes().to_vec(),
                    planned: bx::fs::observe(&dest).expect("observe"),
                },
                mode: bx::fs::Mode::DEFAULT_FILE,
                ownership: bx::journal::Ownership::Owned(bx::state::Mechanism::Own),
            })
            .expect("the write");
    }
    drop(session);
}

#[test]
fn decision_18_plan_over_an_interrupted_session_announces_the_roll_back_and_nothing_else() {
    // P42R1-D2 (A1). Plan showed conflict rows with no diff, and apply then
    // rolled back and created and modified the targets it had not shown.
    let home = guarded_home();
    crashed(home.path());
    let before = snapshot(home.path());

    let output = bx(home.path(), &["plan"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let shown = stdout(&output);
    assert!(shown.contains("  ~ ~/.owned  ("), "{shown}");
    assert!(
        shown.contains("    1   │ -after\n      1 │ +before\n"),
        "{shown}"
    );
    assert!(shown.contains("  ~ ~/.config/made/new.conf  ("), "{shown}");
    assert!(shown.contains("    1   │ -made\n"), "{shown}");
    assert!(
        shown.contains("run `bx plan` again after `bx apply` rolls these back"),
        "{shown}"
    );
    assert!(
        !shown.contains("  + ~/.config/made/new.conf"),
        "a target was decided against the disk before the roll back: {shown}"
    );
    assert_eq!(snapshot(home.path()), before, "plan changed the home");
}

#[test]
fn decision_18_an_apply_that_is_not_confirmed_rolls_nothing_back() {
    // P42R1-D1 (A2). The recovery ran before the question, so a refused apply
    // had already rewritten ~/.owned and deleted new.conf.
    let home = guarded_home();
    crashed(home.path());
    let before = snapshot(home.path());

    let output = bx(home.path(), &["apply"]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("    1   │ -after\n      1 │ +before\n"),
        "{}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("rerun with --yes"),
        "{}",
        stderr(&output)
    );
    assert_eq!(snapshot(home.path()), before, "an unconfirmed apply wrote");
}

#[test]
fn decision_18_a_confirmed_apply_rolls_back_then_stops_and_the_next_apply_converges() {
    // P42R1-D1 (A3). The recovering apply went on to write the targets.
    let home = guarded_home();
    crashed(home.path());

    let recovered = bx(home.path(), &["apply", "--yes"]);

    assert_eq!(recovered.status.code(), Some(2), "{}", stderr(&recovered));
    assert!(
        stdout(&recovered).contains(
            "Rolled back 2 write(s) from an interrupted session; nothing else was applied"
        ),
        "{}",
        stdout(&recovered)
    );
    assert_eq!(
        std::fs::read(home.child(".owned")).expect("put back"),
        b"before\n"
    );
    assert!(
        !home.child(".config/made").exists(),
        "the created directory stayed"
    );
    assert!(
        !home.child(".local/state/bx/journal.mpk").exists(),
        "the journal stayed"
    );

    let planned = bx(home.path(), &["plan"]);
    assert_eq!(planned.status.code(), Some(2), "{}", stderr(&planned));
    assert!(
        stdout(&planned).contains("  + ~/.config/made/new.conf  ("),
        "{}",
        stdout(&planned)
    );
    assert!(
        stdout(&planned).contains("  ~ ~/.owned  ("),
        "{}",
        stdout(&planned)
    );

    let applied = bx(home.path(), &["apply", "--yes"]);
    assert_eq!(applied.status.code(), Some(0), "{}", stderr(&applied));
    assert!(stdout(&applied).ends_with("Applied 2 change(s).\n"));
    assert_eq!(bx(home.path(), &["plan"]).status.code(), Some(0));
}

#[test]
fn decision_18_an_apply_over_a_blocked_interruption_refuses_before_rolling_anything_back() {
    // P42R1-D4 (B). The banner said apply refuses, but apply rolled back the
    // resolvable writes first — deleting new.conf — and then refused.
    let home = guarded_home();
    crashed(home.path());
    std::fs::write(home.child(".owned"), "user edit\n").expect("the user's edit");

    let planned = bx(home.path(), &["plan"]);
    assert_eq!(planned.status.code(), Some(2), "{}", stderr(&planned));
    assert!(
        stdout(&planned).contains("run `bx abandon`"),
        "{}",
        stdout(&planned)
    );

    let before = snapshot(home.path());
    let refused = bx(home.path(), &["apply", "--yes"]);

    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("cannot account for"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(snapshot(home.path()), before, "a refused apply wrote");
    assert!(home.child(".config/made/new.conf").exists());
}

/// The one file in `state`'s directory holding `journal`'s bytes, which is
/// where `bx abandon` set the journal aside.
fn set_aside(state: &bx::state::StateDir, journal: &[u8]) -> std::path::PathBuf {
    let aside: Vec<_> = std::fs::read_dir(state.root())
        .expect("the state directory")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| std::fs::read(path).is_ok_and(|bytes| bytes == journal))
        .collect();
    assert_eq!(aside.len(), 1, "the journal's bytes are kept aside");
    aside.into_iter().next().expect("one")
}

/// All `bx abandon` prints once it set the journal aside at `aside`.
fn abandoned_text(home: &Path, aside: &Path) -> String {
    let shown = aside.strip_prefix(home).expect("under HOME");
    format!(
        "Set the interrupted session aside in ~/{}, touching no other file.\n\
         `bx plan` shows what it left; a file bx cannot account for is a conflict, \
         never overwritten.\n",
        shown.display()
    )
}

#[test]
fn abandon_sets_the_journal_aside_even_when_the_config_does_not_parse() {
    let home = guarded_home();
    crashed(home.path());
    seed(home.path(), "[[target]\nthis is not toml\n");
    let refused = bx(home.path(), &["plan"]);
    assert_eq!(refused.status.code(), Some(1), "the config does not parse");
    let state = bx::state::StateDir::resolve(home.path());
    let journal = std::fs::read(state.journal()).expect("the journal");

    let abandoned = bx(home.path(), &["abandon"]);

    assert_eq!(abandoned.status.code(), Some(0), "{}", stderr(&abandoned));
    assert!(!state.journal().exists(), "the journal is set aside");
    let aside = set_aside(&state, &journal);
    assert_eq!(stdout(&abandoned), abandoned_text(home.path(), &aside));
}

#[test]
fn abandon_sets_a_blocked_interruption_aside_touching_no_destination() {
    let home = guarded_home();
    crashed(home.path());
    std::fs::write(home.child(".owned"), "user edit\n").expect("the user's edit");
    let refused = bx(home.path(), &["apply", "--yes"]);
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("run `bx abandon` to set the interrupted session aside"),
        "{}",
        stderr(&refused)
    );
    let state = bx::state::StateDir::resolve(home.path());
    let journal = std::fs::read(state.journal()).expect("the journal");
    let new_conf = std::fs::read(home.child(".config/made/new.conf")).expect("new.conf");

    let abandoned = bx(home.path(), &["abandon"]);

    assert_eq!(abandoned.status.code(), Some(0), "{}", stderr(&abandoned));
    assert!(!state.journal().exists(), "the journal is set aside");
    let aside = set_aside(&state, &journal);
    assert_eq!(stdout(&abandoned), abandoned_text(home.path(), &aside));
    assert_eq!(
        std::fs::read(home.child(".owned")).expect("kept"),
        b"user edit\n"
    );
    assert_eq!(
        std::fs::read(home.child(".config/made/new.conf")).expect("kept"),
        new_conf
    );

    let replanned = bx(home.path(), &["plan"]);
    let text = stdout(&replanned);
    assert_eq!(replanned.status.code(), Some(2), "{}", stderr(&replanned));
    assert!(!text.contains("interrupted"), "{text}");
    assert!(
        text.lines().any(|line| line.starts_with("  ! ~/.owned ")),
        "{text}"
    );
    assert!(text.contains(", 1 conflict,"), "{text}");
    let applied = bx(home.path(), &["apply", "--yes"]);
    assert_eq!(applied.status.code(), Some(2), "{}", stderr(&applied));
    assert_eq!(
        std::fs::read(home.child(".owned")).expect("kept"),
        b"user edit\n",
        "a conflict is never overwritten"
    );
}

#[test]
fn abandon_with_no_interrupted_session_says_so_and_succeeds() {
    let home = guarded_home();

    let abandoned = bx(home.path(), &["abandon"]);

    assert_eq!(abandoned.status.code(), Some(0), "{}", stderr(&abandoned));
    assert_eq!(stdout(&abandoned), "No interrupted session to abandon.\n");
}

#[test]
fn d1_a_secret_is_listed_planned_without_its_plaintext_and_applied_private() {
    use age::secrecy::ExposeSecret as _;
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    let home = guarded_home();
    #[expect(
        deprecated,
        reason = "age prefers its post-quantum identities; users' existing X25519 ones stay readable"
    )]
    let key = age::x25519::Identity::generate();
    std::fs::create_dir_all(home.child(".config/age")).expect("~/.config/age");
    std::fs::write(
        home.child(".config/age/key.txt"),
        key.to_string().expose_secret(),
    )
    .expect("the identity");
    std::fs::create_dir_all(home.child(".local/state/bx")).expect("the state directory");
    std::fs::write(
        home.child(".local/state/bx/local.toml"),
        "[secrets]\nidentity = \"~/.config/age/key.txt\"\n",
    )
    .expect("local.toml");

    let recipient = key.to_public();
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as _)).expect("a recipient");
    let mut ciphertext = Vec::new();
    let mut writer = encryptor.wrap_output(&mut ciphertext).expect("the output");
    writer.write_all(b"hunter2\n").expect("the plaintext");
    writer.finish().expect("the stream");
    std::fs::create_dir_all(home.child(".config/bx/secrets")).expect("secrets/");
    std::fs::write(home.child(".config/bx/secrets/token.age"), ciphertext).expect("ciphertext");
    seed(
        home.path(),
        "[[target]]\npath = \"~/.token\"\nsecret = \"secrets/token.age\"\nmode = \"0600\"\n",
    );

    let listed = bx(home.path(), &["secret", "list"]);
    assert_eq!(listed.status.code(), Some(0), "{}", stderr(&listed));
    assert_eq!(
        stdout(&listed),
        "  ~/.token  secrets/token.age  decryptable\n"
    );

    let planned = bx(home.path(), &["plan"]);
    assert_eq!(planned.status.code(), Some(2), "{}", stderr(&planned));
    assert!(
        !stdout(&planned).contains("hunter2"),
        "{}",
        stdout(&planned)
    );

    let applied = bx(home.path(), &["apply", "--yes"]);
    assert_eq!(applied.status.code(), Some(0), "{}", stderr(&applied));
    assert!(
        !stdout(&applied).contains("hunter2"),
        "{}",
        stdout(&applied)
    );
    assert_eq!(
        std::fs::read(home.child(".token")).expect("written"),
        b"hunter2\n"
    );
    let mode = std::fs::metadata(home.child(".token"))
        .expect("the secret")
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, 0o600);

    let again = bx(home.path(), &["plan"]);
    assert_eq!(again.status.code(), Some(0), "{}", stdout(&again));
}

#[test]
fn add_then_rm_round_trips_the_file_and_the_layer_through_the_binary() {
    let home = guarded_home();
    seed(home.path(), "# mine\n");
    std::fs::write(home.child(".tool.rc"), b"one\r\ntwo").expect("the file");

    let added = bx(home.path(), &["add", "~/.tool.rc"]);
    assert_eq!(added.status.code(), Some(0), "{}", stderr(&added));
    assert!(
        stdout(&added).starts_with("  + ~/.tool.rc  (copied to files/.tool.rc)\n"),
        "{}",
        stdout(&added)
    );
    assert_eq!(
        std::fs::read(home.child(".config/bx/files/.tool.rc")).expect("the copy"),
        b"one\r\ntwo"
    );
    let planned = bx(home.path(), &["plan"]);
    assert_eq!(planned.status.code(), Some(0), "{}", stdout(&planned));

    let removed = bx(home.path(), &["rm", "--yes", "~/.tool.rc"]);
    assert_eq!(removed.status.code(), Some(0), "{}", stderr(&removed));
    assert_eq!(
        std::fs::read(home.child(".tool.rc")).expect("still there"),
        b"one\r\ntwo"
    );
    assert_eq!(
        std::fs::read_to_string(home.child(".config/bx/bx.toml")).expect("bx.toml"),
        "# mine\n"
    );

    // The path is required, as the README spells it: `bx add PATH`, and a
    // command line without one is a usage error, not a run.
    for command in ["add", "rm"] {
        let unnamed = bx(home.path(), &[command]);
        assert_eq!(unnamed.status.code(), Some(64), "{}", stderr(&unnamed));
        assert!(stderr(&unnamed).contains("<PATH>"), "{}", stderr(&unnamed));

        let help = bx(home.path(), &[command, "--help"]);
        assert_eq!(help.status.code(), Some(0), "{}", stderr(&help));
        // Both take `--yes`, so each usage line reads `[OPTIONS] <PATH>`.
        let usage = format!("Usage: bx {command} [OPTIONS] <PATH>\n");
        assert!(stdout(&help).contains(&usage), "{}", stdout(&help));
        assert!(!stdout(&help).contains("TARGET"), "{}", stdout(&help));
    }
}

#[test]
fn init_on_a_fresh_machine_creates_the_repo_and_a_second_init_writes_nothing() {
    let home = guarded_home();
    home.write(".zshrc", "z\n");

    let first = bx(home.path(), &["init", "--yes"]);
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert!(
        stdout(&first).starts_with("Created the config repo ~/.config/bx with bx.toml.\n"),
        "{}",
        stdout(&first)
    );
    assert_eq!(
        std::fs::read_to_string(home.child(".config/bx/bx.toml")).expect("bx.toml"),
        bx::init::HEADER
    );
    assert!(
        !home.child(".config/bx/files").exists(),
        "a non-interactive init adopts nothing"
    );

    let before = snapshot(home.path());
    for args in [&["init", "--yes"][..], &["init"]] {
        let again = bx(home.path(), args);
        assert_eq!(again.status.code(), Some(0), "{args:?}: {}", stderr(&again));
        assert_eq!(
            stdout(&again),
            "Using the config repo ~/.config/bx.\n\
             Plan: 0 to create, 0 to modify, 0 conflict, 0 blocked, 0 unchanged.\n\
             Already set up: nothing to apply. Manage a file with `bx add PATH`; change an \
             answer with `bx init --set NAME=VALUE`.\n"
        );
        assert_eq!(snapshot(home.path()), before, "{args:?} wrote");
    }
    let planned = bx(home.path(), &["plan"]);
    assert_eq!(planned.status.code(), Some(0), "{}", stdout(&planned));
}

#[test]
fn init_without_a_terminal_names_each_unset_value_and_its_flag_and_writes_nothing() {
    let home = guarded_home();
    seed(
        home.path(),
        "[[value]]\nname = \"who\"\nkind = \"string\"\nrequired = true\n\n\
         [[value]]\nname = \"mail\"\nkind = \"email\"\nrequired = true\n\n\
         [[target]]\npath = \"~/.greeting\"\ncontent = \"hi {{who}} at {{mail}}\\n\"\n",
    );
    let before = snapshot(home.path());

    for args in [
        &["init"][..],
        &["init", "--yes"],
        &["init", "--yes", "--set", "who=x"],
    ] {
        let output = bx(home.path(), args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let said = stderr(&output);
        assert!(
            said.contains("bx init --set mail=VALUE"),
            "{args:?}: {said}"
        );
        assert!(said.contains("nothing was written"), "{args:?}: {said}");
        assert_eq!(snapshot(home.path()), before, "{args:?} wrote");
    }

    let bad = bx(home.path(), &["init", "--yes", "--set", "mail=nope"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("--set mail"), "{}", stderr(&bad));
    assert_eq!(snapshot(home.path()), before);

    let answered = bx(
        home.path(),
        &[
            "init",
            "--yes",
            "--set",
            "mail=a@b.invalid",
            "--set",
            "who=there",
        ],
    );
    assert_eq!(answered.status.code(), Some(0), "{}", stderr(&answered));
    assert!(
        stdout(&answered).starts_with(
            "Using the config repo ~/.config/bx.\n\
                 Saved this account's answers to ~/.local/state/bx/local.toml.\n"
        ),
        "{}",
        stdout(&answered)
    );
    assert_eq!(
        std::fs::read(home.child(".greeting")).expect("applied"),
        b"hi there at a@b.invalid\n"
    );
    let local = home.child(".local/state/bx/local.toml");
    assert!(
        std::fs::read_to_string(&local)
            .expect("local.toml")
            .ends_with("[values]\nwho = \"there\"\nmail = \"a@b.invalid\"\n"),
        "answers are written in declaration order"
    );
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&local)
            .expect("stat")
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode, 0o600);
    }
    assert!(
        !std::fs::read_to_string(home.child(".config/bx/bx.toml"))
            .expect("bx.toml")
            .contains("there"),
        "no answer reaches the repo"
    );

    let converged = snapshot(home.path());
    let again = bx(home.path(), &["init"]);
    assert_eq!(again.status.code(), Some(0), "{}", stderr(&again));
    assert_eq!(snapshot(home.path()), converged, "a second init wrote");
}

#[test]
fn init_with_pending_work_and_no_yes_or_terminal_refuses_as_apply_does() {
    let home = guarded_home();
    seed(home.path(), A_TARGET);

    let output = bx(home.path(), &["init"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout(&output).starts_with("Using the config repo ~/.config/bx.\n  + ~/.a"),
        "{}",
        stdout(&output)
    );
    assert!(
        stderr(&output).contains("rerun with --yes"),
        "{}",
        stderr(&output)
    );
    // It names no command and claims only what is true of every command that
    // reaches it.
    assert!(
        stderr(&output).contains("nothing in the plan above was applied")
            && !stderr(&output).contains("bx apply"),
        "{}",
        stderr(&output)
    );
    assert!(!home.child(".a").exists());
}

#[test]
fn init_over_a_file_where_the_repo_goes_refuses_it_and_does_not_say_to_run_init() {
    let home = guarded_home();
    std::fs::create_dir_all(home.child(".config")).expect("the config home");
    std::fs::write(home.child(".config/bx"), "mine\n").expect("a file");
    let before = snapshot(home.path());

    for args in [&["init"][..], &["init", "--yes"]] {
        let output = bx(home.path(), args);

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        let said = stderr(&output);
        assert!(said.contains("is not a directory"), "{args:?}: {said}");
        assert!(
            !said.contains("run `bx init` to create"),
            "{args:?}: {said}"
        );
        assert_eq!(snapshot(home.path()), before, "{args:?} wrote");
    }
}

/// `git args` in `dir`, against `home`'s configuration only.
fn git(home: &Path, dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=bx test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn sync_fast_forwards_applies_and_exits_zero_and_refuses_a_diverged_branch_with_one() {
    let home = guarded_home();
    let remote = home.child("remote.git");
    std::fs::create_dir_all(&remote).expect("remote");
    git(
        home.path(),
        &remote,
        &["init", "--quiet", "--bare", "-b", "master"],
    );
    seed(home.path(), "");
    let repo = home.child(".config/bx");
    git(home.path(), &repo, &["init", "--quiet", "-b", "master"]);
    git(home.path(), &repo, &["add", "-A"]);
    git(home.path(), &repo, &["commit", "--quiet", "-m", "seed"]);
    let url = remote.to_str().expect("UTF-8");
    git(home.path(), &repo, &["remote", "add", "origin", url]);
    git(
        home.path(),
        &repo,
        &["push", "--quiet", "-u", "origin", "master"],
    );

    let other = home.child("other");
    let other_s = other.to_str().expect("UTF-8");
    git(
        home.path(),
        home.path(),
        &["clone", "--quiet", url, other_s],
    );
    std::fs::write(other.join("bx.toml"), A_TARGET).expect("bx.toml");
    git(home.path(), &other, &["commit", "--quiet", "-am", "a"]);
    git(home.path(), &other, &["push", "--quiet"]);

    let synced = bx(home.path(), &["sync", "--yes"]);
    assert_eq!(synced.status.code(), Some(0), "{}", stderr(&synced));
    assert!(
        stdout(&synced).starts_with("Fast-forwarded master by 1 commit(s) from origin/master.\n"),
        "{}",
        stdout(&synced)
    );
    assert_eq!(std::fs::read(home.child(".a")).expect("written"), b"a\n");

    std::fs::write(other.join("theirs.toml"), "").expect("theirs");
    git(home.path(), &other, &["add", "-A"]);
    git(home.path(), &other, &["commit", "--quiet", "-m", "theirs"]);
    git(home.path(), &other, &["push", "--quiet"]);
    std::fs::write(repo.join("mine.toml"), "").expect("mine");
    git(home.path(), &repo, &["add", "-A"]);
    git(home.path(), &repo, &["commit", "--quiet", "-m", "mine"]);
    let mine = git(home.path(), &repo, &["rev-parse", "HEAD"]);

    let diverged = bx(home.path(), &["sync", "--yes"]);
    assert_eq!(diverged.status.code(), Some(1), "{}", stdout(&diverged));
    assert!(
        stderr(&diverged).contains("have diverged"),
        "{}",
        stderr(&diverged)
    );
    assert_eq!(git(home.path(), &repo, &["rev-parse", "HEAD"]), mine);
}

#[test]
fn update_check_exits_two_when_something_moved_and_background_and_snooze_parse_as_the_hook_calls_them()
 {
    let home = guarded_home();
    // An upstream at `~/upstream`, reached as https://example.invalid/upstream.
    let upstream = home.child("upstream");
    std::fs::create_dir_all(&upstream).expect("the upstream");
    git(home.path(), &upstream, &["init", "--quiet", "-b", "master"]);
    std::fs::write(upstream.join("f"), "f\n").expect("a file");
    git(home.path(), &upstream, &["add", "-A"]);
    git(home.path(), &upstream, &["commit", "--quiet", "-m", "f"]);
    let tip = git(home.path(), &upstream, &["rev-parse", "HEAD"]);
    std::fs::write(
        home.child(".gitconfig"),
        format!(
            "[url \"file://{}/\"]\n\tinsteadOf = https://example.invalid/\n",
            home.path().display()
        ),
    )
    .expect("~/.gitconfig");
    seed(
        home.path(),
        "[[external]]\npath = \"~/.local/share/up\"\nurl = \"https://example.invalid/upstream\"\n\
         branch = \"master\"\n",
    );

    let checked = bx(home.path(), &["update", "--check"]);
    assert_eq!(checked.status.code(), Some(2), "{}", stderr(&checked));
    assert_eq!(
        stdout(&checked),
        format!("~/.local/share/up: locks master at {}\n", &tip[..12])
    );
    assert_eq!(stderr(&checked), "", "a usage error says so here");
    assert!(!home.child(".config/bx/bx.lock").exists(), "nothing locked");

    // The hook's own calls, as it makes them: nothing on standard output or
    // standard error, and no usage error.
    let background = bx(home.path(), &["update", "--background"]);
    assert_eq!(background.status.code(), Some(0), "{}", stderr(&background));
    assert_eq!(stdout(&background), "");
    assert_eq!(stderr(&background), "");

    let snoozed = bx(home.path(), &["update", "--snooze"]);
    assert_eq!(snoozed.status.code(), Some(0), "{}", stderr(&snoozed));
    assert_eq!(
        stdout(&snoozed),
        "bx will ask about updates again in 7d; run `bx update` any time before.\n"
    );
    assert_eq!(stderr(&snoozed), "");
    assert!(
        !home.child(".local/state/bx/update/available").exists(),
        "the offer is dropped"
    );
}

#[test]
fn update_check_exits_one_when_it_could_not_reach_an_external() {
    let home = guarded_home();
    // https://example.invalid/upstream leads to `~/upstream`, which is not there.
    std::fs::write(
        home.child(".gitconfig"),
        format!(
            "[url \"file://{}/\"]\n\tinsteadOf = https://example.invalid/\n",
            home.path().display()
        ),
    )
    .expect("~/.gitconfig");
    seed(
        home.path(),
        "[[external]]\npath = \"~/.local/share/up\"\nurl = \"https://example.invalid/upstream\"\n\
         branch = \"master\"\n",
    );

    let checked = bx(home.path(), &["update", "--check"]);
    assert_eq!(checked.status.code(), Some(1), "{}", stderr(&checked));
    assert!(
        stdout(&checked).starts_with("~/.local/share/up: not checked: "),
        "{}",
        stdout(&checked)
    );
    assert!(!home.child(".config/bx/bx.lock").exists(), "nothing locked");
}

#[test]
fn a_command_with_no_body_exits_one_saying_so_and_does_not_panic() {
    let home = guarded_home();

    for (args, named) in [
        (&["shell-init", "zsh"][..], "bx shell-init"),
        // With no shell named, still not built rather than a usage error.
        (&["shell-init"][..], "bx shell-init"),
        (&["__complete", "x"][..], "bx __complete"),
    ] {
        let output = bx(home.path(), args);

        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert_eq!(
            stderr(&output),
            format!("{named} is not built yet in this release of bx.\n")
        );
        assert_eq!(stdout(&output), "");
    }
}

#[test]
fn a_command_line_bx_cannot_parse_exits_64_and_writes_nothing() {
    let home = guarded_home();
    seed(home.path(), A_TARGET);

    for args in [
        &["--no-such-flag"][..],
        &["no-such-command"],
        &["apply", "--no-such-flag"],
        &["update", "--yes", "--check"],
        // A missing subcommand prints its help, to standard error, as the
        // usage error it is.
        &["secret"],
    ] {
        let output = bx(home.path(), args);

        assert_eq!(
            output.status.code(),
            Some(64),
            "{args:?}: {}",
            stderr(&output)
        );
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(!stderr(&output).is_empty(), "{args:?}");
        assert!(!home.child(".a").exists(), "{args:?}");
    }

    // Asked for, help and the version are answers, not usage errors.
    for args in [
        &["--help"][..],
        &["-h"],
        &["apply", "--help"],
        &["--version"],
    ] {
        let output = bx(home.path(), args);

        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(!stdout(&output).is_empty(), "{args:?}");
    }
}

#[test]
fn help_names_only_what_each_command_does() {
    let home = guarded_home();

    let help = bx(home.path(), &["--help"]);
    assert_eq!(help.status.code(), Some(0), "{}", stderr(&help));
    let text = stdout(&help);
    assert!(
        text.contains("List declared secrets, and whether each decrypts here"),
        "{text}"
    );
    assert!(
        text.contains("Begin managing a config file, or a directory of them"),
        "{text}"
    );
    assert!(text.contains("(not built yet)"), "{text}");
    for unbuilt in ["rotate", "Set,", "a tool,", "or a secret"] {
        assert!(!text.contains(unbuilt), "{unbuilt:?} in {text}");
    }

    let secret = bx(home.path(), &["secret", "--help"]);
    assert_eq!(secret.status.code(), Some(0), "{}", stderr(&secret));
    let commands: Vec<&str> = stdout(&secret)
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(commands, ["list", "help"]);
}

#[test]
fn the_short_and_long_version_flags_print_the_same_build_details() {
    let home = guarded_home();

    let short = bx(home.path(), &["-V"]);
    let long = bx(home.path(), &["--version"]);

    assert_eq!(short.status.code(), Some(0), "{}", stderr(&short));
    assert_eq!(long.status.code(), Some(0), "{}", stderr(&long));
    assert_eq!(stdout(&short), stdout(&long));
    let lines: Vec<&str> = stdout(&short).lines().collect();
    assert_eq!(lines.len(), 5, "{}", stdout(&short));
    assert_eq!(lines[0], format!("bx {}", bx::VERSION));
    for (line, label) in lines[1..]
        .iter()
        .zip(["commit:  ", "profile: ", "rustc:   ", "built:   "])
    {
        assert!(line.starts_with(label), "{line}");
    }
}

/// A `curl` on a tempdir `PATH` that serves this tree's `install.sh`, a
/// `releases/latest` naming `latest`, and whatever release assets
/// [`publish`] has put under `served/assets/TAG`, writing to the file `-o`
/// names or to standard output. Until something is published it serves no
/// release asset at all: a `bx self-upgrade` that tried to install would fail
/// rather than replace the binary under test. Returns the `PATH` and the file
/// each request is appended to.
fn served(home: &Path, latest: &str) -> (std::ffi::OsString, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;

    let root = home.join("served");
    let bin = home.join("served-bin");
    std::fs::create_dir_all(&root).expect("the served root");
    std::fs::create_dir_all(&bin).expect("the stub directory");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"),
        root.join("install.sh"),
    )
    .expect("the installer");
    std::fs::write(
        root.join("latest.json"),
        format!("{{\"tag_name\": \"{latest}\"}}\n"),
    )
    .expect("the latest release");
    let requests = root.join("requests");
    let curl = bin.join("curl");
    std::fs::write(
        &curl,
        format!(
            "#!/bin/sh\n\
             out=\n\
             while [ $# -gt 0 ]; do\n\
             case \"$1\" in\n\
             -o) out=\"$2\"; shift 2 ;;\n\
             -*) shift ;;\n\
             *) url=\"$1\"; shift ;;\n\
             esac\n\
             done\n\
             printf '%s\\n' \"$url\" >>'{requests}'\n\
             case \"$url\" in\n\
             */install.sh) src='{root}/install.sh' ;;\n\
             */releases/latest) src='{root}/latest.json' ;;\n\
             */releases/download/*) src=\"{root}/assets/${{url#*/releases/download/}}\" ;;\n\
             *) src= ;;\n\
             esac\n\
             [ -n \"$src\" ] && [ -f \"$src\" ] || {{ echo \"404 $url\" >&2; exit 22; }}\n\
             if [ -n \"$out\" ]; then cp \"$src\" \"$out\"; else cat \"$src\"; fi\n",
            requests = requests.display(),
            root = root.display(),
        ),
    )
    .expect("the stub curl");
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).expect("executable");
    // A test thread that forks while the stub is open for writing keeps it
    // busy until its child execs; wait that out before bx runs it.
    for _ in 0..200 {
        match std::process::Command::new(&curl).arg("warm-up").output() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            other => {
                other.expect("the stub curl runs");
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&requests);
    let system = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&system)))
        .expect("a PATH");
    (path, requests)
}

/// `bx self-upgrade ARGS` with `path` as its `PATH`.
fn self_upgrade(home: &Path, path: &std::ffi::OsStr, args: &[&str]) -> Output {
    bx_command()
        .arg("self-upgrade")
        .args(args)
        .env("HOME", home)
        .env("PATH", path)
        .output()
        .expect("run bx")
}

/// The `bx` a published release installs: a script that names its tag.
fn release_bx(tag: &str) -> String {
    format!("#!/bin/sh\necho {tag}\n")
}

/// Publish `tag` behind [`served`]'s stub, in the layout the release job
/// uploads: the tarball holding [`release_bx`], and its `.sha256`. With
/// `tampered`, the checksum is of other bytes, as when the tarball was
/// altered after it was summed.
fn publish(home: &Path, tag: &str, tampered: bool) {
    use bx::hash::ContentHash;

    let assets = home.join("served/assets").join(tag);
    let staging = home.join("staging");
    std::fs::create_dir_all(&assets).expect("the release assets");
    std::fs::create_dir_all(&staging).expect("the staging directory");
    std::fs::write(staging.join("bx"), release_bx(tag)).expect("the released bx");
    // The target install.sh picks on this machine, as the release job names
    // its assets.
    let os = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "unknown-linux-musl"
    };
    let asset = format!("bx-{}-{os}.tar.gz", std::env::consts::ARCH);
    let status = std::process::Command::new("tar")
        .arg("-czf")
        .arg(assets.join(&asset))
        .arg("-C")
        .arg(&staging)
        .arg("bx")
        .status()
        .expect("run tar");
    assert!(status.success(), "tar: {status}");
    let tarball = std::fs::read(assets.join(&asset)).expect("the tarball");
    let summed = if tampered {
        [tarball.as_slice(), b"tampered"].concat()
    } else {
        tarball
    };
    std::fs::write(
        assets.join(format!("{asset}.sha256")),
        format!("{}  {asset}\n", ContentHash::of(&summed).to_hex()),
    )
    .expect("the checksum");
}

/// A copy of the binary under test in `home/install`, so the directory
/// `bx self-upgrade` replaces itself in is a tempdir rather than the build's
/// own `target` directory. Returns the copy and its bytes.
fn installed_copy(home: &Path) -> (std::path::PathBuf, Vec<u8>) {
    let dir = home.join("install");
    std::fs::create_dir_all(&dir).expect("the install directory");
    let exe = dir.join("bx");
    std::fs::copy(env!("CARGO_BIN_EXE_bx"), &exe).expect("a copy of bx");
    let bytes = std::fs::read(&exe).expect("the copy's bytes");
    (exe, bytes)
}

/// `EXE self-upgrade` with `path` as its `PATH`, retrying only while the
/// freshly written copy is still held open by another test thread's fork, as
/// [`served`] waits out its stub.
fn self_upgrade_copy(exe: &Path, home: &Path, path: &std::ffi::OsStr) -> Output {
    for _ in 0..200 {
        match std::process::Command::new(exe)
            .arg("self-upgrade")
            .env_clear()
            .envs(inherited())
            .env("HOME", home)
            .env("PATH", path)
            .stdin(std::process::Stdio::null())
            .output()
        {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            other => return other.expect("run the copy of bx"),
        }
    }
    panic!("the copy of bx stayed busy");
}

#[test]
fn self_upgrade_check_exits_two_when_a_newer_release_exists_and_installs_nothing() {
    let home = guarded_home();
    let (path, requests) = served(home.path(), "v999.0.0");

    let output = self_upgrade(home.path(), &path, &["--check"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "bx v{} is installed; v999.0.0 is available. Run `bx self-upgrade`.\n",
            bx::VERSION
        )
    );
    let requests = std::fs::read_to_string(requests).expect("the requests");
    assert!(!requests.contains("/download/"), "{requests}");
}

#[test]
fn self_upgrade_at_the_latest_release_exits_zero_and_installs_nothing() {
    let home = guarded_home();
    let tag = format!("v{}", bx::VERSION);
    let (path, requests) = served(home.path(), &tag);

    let check = self_upgrade(home.path(), &path, &["--check"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(stdout(&check), format!("bx {tag} is the latest release.\n"));

    let upgrade = self_upgrade(home.path(), &path, &[]);
    assert_eq!(upgrade.status.code(), Some(0), "{}", stderr(&upgrade));
    assert_eq!(
        stdout(&upgrade),
        format!(
            "bx {tag} is already the latest release, {tag}; nothing to do. `--force` reinstalls {tag}.\n"
        )
    );
    let requests = std::fs::read_to_string(requests).expect("the requests");
    assert!(!requests.contains("/download/"), "{requests}");
}

#[test]
fn self_upgrade_replaces_the_running_binary_with_the_latest_release() {
    let home = guarded_home();
    let (path, requests) = served(home.path(), "v999.0.0");
    publish(home.path(), "v999.0.0", false);
    let (exe, _) = installed_copy(home.path());
    // Where the kernel says the copy is, which is the directory bx names, as
    // `~/install` wherever no link lies on the way to the home.
    let dir = std::fs::canonicalize(home.path().join("install")).expect("the install directory");
    let shown = bx::paths::to_portable(&dir, home.path());

    let output = self_upgrade_copy(&exe, home.path(), &path);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "Installing bx v999.0.0 over v{} in {shown}...\nInstalled bx v999.0.0.\n",
            bx::VERSION,
        )
    );
    assert_eq!(
        std::fs::read_to_string(&exe).expect("the installed bx"),
        release_bx("v999.0.0")
    );
    assert_eq!(
        std::fs::read_link(dir.join("userbox")).expect("the userbox link"),
        Path::new("bx")
    );
    let requests = std::fs::read_to_string(requests).expect("the requests");
    assert!(
        requests.contains("/releases/download/v999.0.0/"),
        "{requests}"
    );
}

#[test]
fn self_upgrade_refuses_a_release_whose_checksum_does_not_match() {
    let home = guarded_home();
    let (path, _) = served(home.path(), "v999.0.0");
    publish(home.path(), "v999.0.0", true);
    let (exe, before) = installed_copy(home.path());

    let output = self_upgrade_copy(&exe, home.path(), &path);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("checksum mismatch"),
        "{}",
        stderr(&output)
    );
    assert!(
        !stdout(&output).contains("Installed"),
        "{}",
        stdout(&output)
    );
    assert!(
        std::fs::read(&exe).expect("the bx that ran") == before,
        "the binary was replaced despite the bad checksum"
    );
    assert!(
        !home.path().join("install/userbox").exists(),
        "a userbox link was made despite the bad checksum"
    );
}

#[test]
fn self_upgrade_check_and_force_are_exclusive() {
    let home = guarded_home();
    let output = bx(home.path(), &["self-upgrade", "--check", "--force"]);
    assert_eq!(output.status.code(), Some(64), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("cannot be used with"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn upgrade_check_and_yes_are_exclusive() {
    let home = guarded_home();
    let output = bx(home.path(), &["upgrade", "--check", "--yes"]);
    assert_eq!(output.status.code(), Some(64), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("the argument '--check' cannot be used with '--yes'"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn upgrade_check_with_nothing_declared_exits_zero_and_writes_nothing() {
    let home = guarded_home();
    seed(home.path(), "");
    let (path, requests) = served(home.path(), &format!("v{}", bx::VERSION));
    let served = home.child("served");
    let mine = |root: &Path| {
        snapshot(root)
            .into_iter()
            .filter(|(path, ..)| !path.starts_with(&served))
            .collect::<Vec<_>>()
    };
    let before = mine(home.path());

    let checked = bx_command()
        .args(["upgrade", "--check"])
        .env("HOME", home.path())
        .env("PATH", &path)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run bx");

    assert_eq!(checked.status.code(), Some(0), "{}", stderr(&checked));
    assert_eq!(
        stdout(&checked),
        format!("bx v{} is the latest release.\n", bx::VERSION),
        "only the binary's check reports, and nothing is planned or applied"
    );
    assert_eq!(mine(home.path()), before, "a check wrote");
    let requests = std::fs::read_to_string(requests).expect("the requests");
    assert!(!requests.contains("/download/"), "{requests}");
}

#[test]
fn self_update_is_a_visible_alias_of_self_upgrade() {
    let home = guarded_home();
    let upgrade = bx(home.path(), &["self-upgrade", "--help"]);
    let update = bx(home.path(), &["self-update", "--help"]);

    assert_eq!(upgrade.status.code(), Some(0), "{}", stderr(&upgrade));
    assert_eq!(update.status.code(), Some(0), "{}", stderr(&update));
    assert_eq!(stdout(&update), stdout(&upgrade));
    assert!(
        stdout(&upgrade).contains("Install the latest release over this one"),
        "{}",
        stdout(&upgrade)
    );

    // Visible: the top-level help names it, however clap wraps the line.
    let help = bx(home.path(), &["--help"]);
    let words = stdout(&help)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(words.contains("[alias: self-update]"), "{}", stdout(&help));
}

#[test]
fn self_update_check_reports_exactly_as_self_upgrade_check() {
    for (tag, code) in [("v999.0.0".to_owned(), 2), (format!("v{}", bx::VERSION), 0)] {
        let home = guarded_home();
        let (path, requests) = served(home.path(), &tag);
        let check = |spelling: &str| {
            bx_command()
                .args([spelling, "--check"])
                .env("HOME", home.path())
                .env("PATH", &path)
                .output()
                .expect("run bx")
        };

        let upgrade = check("self-upgrade");
        let update = check("self-update");

        assert_eq!(upgrade.status.code(), Some(code), "{}", stderr(&upgrade));
        assert_eq!(update.status.code(), Some(code), "{}", stderr(&update));
        assert_eq!(stdout(&update), stdout(&upgrade));
        let requests = std::fs::read_to_string(requests).expect("the requests");
        assert!(!requests.contains("/download/"), "{requests}");
    }
}
