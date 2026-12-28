# The audit

Most of bx was written by coding agents. This page says which code a person has
to read, how that reading is recorded, and how to see what nobody has read yet.

## How it works

bx uses [countersign](https://github.com/getkono/countersign). When a person has
read a file, they sign its exact content with their SSH key, and the signature is
committed under [`.countersign/`](../.countersign). Any later change to the file,
by a person or an agent, makes it unreviewed again.

A human audited the core parts of bx and the seams between them before this
record existed. That audit is not counted here. Only signatures are, so the
record starts from zero.

## What is in scope

The audit starts with the code that can do the most harm:

| Scope | What it covers |
|---|---|
| `write-path` | Writing files, the journal, saved state, recovery and restore, and the guard on environment variables: `fs`, `journal`, `state`, `recover`, `restore` and `env_guard` in `src/` |
| `trust-edge` | How bx reaches your machine and handles secrets: `install.sh`, `src/upgrade.rs`, `src/secret.rs`, `build.rs`, and the release workflow and its configuration |

[`.countersign/config.toml`](../.countersign/config.toml) is the exact list. It
and the list of signers are always in scope.

**Everything else is not audited**, and the report only counts those files. That
includes the planner, the configuration parser, shell generation, git handling
and test files. `Cargo.toml` and the toolchain files can be signed, and a change
after that is reported but never blocks. Nobody signs `Cargo.lock`; CI checks it against known advisories.

As the settled part of bx grows, so will the scope.

## See where it stands

Every CI run on `master` and on pull requests publishes the report in its
summary, under **Audit status**:
[recent runs](https://github.com/getkono/bx/actions/workflows/ci.yml?query=branch%3Amaster).

To produce it yourself, in a full clone:

```bash
countersign check --report
```

The report names the files in scope that need attention, then counts how many
still need review. A file in scope that it does not name has been audited exactly
as it is.

- `new`: nobody has signed it.
- `changed`: it was audited, then changed. The date is that of the last audit.
- `removed`: it is gone, and nobody has signed the removal.
- `withdrawn`: an audit was taken back, with the reason.
- `waived`: a person signed that this version may ship unread, with the reason.
  It does not count as needing review, but nobody has read it.

## What blocks a release

Nothing yet. The report is information until every file in scope has been signed
once. After that, `countersign check` will run before a release and stop one that
contains unsigned, unwaived changes.

## What a signature does not mean

It proves that the holder of a key approved those exact bytes. It does not prove
the code is correct, and it does not cover the dependencies or unaudited code
around it. bx has one maintainer and one signer, so it is not a second opinion.
Someone who can push to this repository could also remove the check.
