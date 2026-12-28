//! Age secrets, decrypted in-process.
//!
//! A secret target's body is an age file in the config repo, and what lands at
//! the target is its plaintext. Decryption happens here, in this process, with
//! the `age` crate: the static binary needs no `age`, `rage` or `sops` on the
//! machine, and no plaintext passes through a pipe or a temporary file on its
//! way to the atomic writer.
//!
//! # The identity
//!
//! One file, named by `identity` under `[secrets]` in the account's
//! `local.toml`, and [`DEFAULT_IDENTITY`] — the account's existing ssh ed25519
//! key — when it names none. Either kind age reads is accepted:
//!
//! * an **age identity file**, one `AGE-SECRET-KEY-1…` or post-quantum
//!   `AGE-SECRET-KEY-PQ-1…` key per line, with blank lines and `#` comments
//!   allowed, as `age-keygen` writes it; or the same file encrypted with a
//!   passphrase, as `age -p` writes it;
//! * an **ssh private key** age supports, in the OpenSSH or PEM format `ssh-keygen`
//!   writes, with or without a passphrase.
//!
//! # Nothing asks unless the caller says it may
//!
//! A passphrase-protected identity is **locked**, and [`Unlock`] is the only
//! way to open one. `bx plan` and `bx apply` decide every target with
//! [`Unlock::Never`], so a locked identity is a refusal naming the fix, never a
//! prompt: `apply` runs from scripts and timers, and a run that stopped to ask
//! would hang there with nobody to answer. Only `bx secret list` passes
//! [`Unlock::Ask`], and only when standard input is a terminal.
//!
//! Every call reads and unlocks the identity afresh. A passphrase entered for
//! one secret is not kept for the next one: bx does not cache it, and caching
//! it is not a decision to make by accident.

use std::io::{BufReader, Read as _};
use std::path::Path;

use age::armor::ArmoredReader;
use age::secrecy::SecretString;
use age::{DecryptError, Decryptor};

/// The identity used when `local.toml` names none: the account's existing ssh
/// ed25519 key, spelled portably.
pub const DEFAULT_IDENTITY: &str = "~/.ssh/id_ed25519";

/// The largest identity file bx reads. An ssh key or an age identity file is a
/// few kilobytes; anything much larger is not one, and is not read into memory
/// to find that out.
const IDENTITY_LIMIT: u64 = 64 * 1024;

/// The prefix of the binary age format, and of its armored form.
const AGE_HEADER: &str = "age-encryption.org/";
/// The first line of an armored age file.
const AGE_ARMOR: &str = "-----BEGIN AGE ENCRYPTED FILE-----";

/// A passphrase, held so it is zeroed when dropped and never printed.
pub type Passphrase = SecretString;

/// Whether, and how, a locked identity may be unlocked.
pub enum Unlock<'a> {
    /// Never ask. What `plan` and `apply` use.
    Never,
    /// Ask through this function, which is handed the identity as the user
    /// would spell it and returns the passphrase, or `None` when the user gave
    /// none.
    Ask(&'a mut dyn FnMut(&str) -> Option<Passphrase>),
}

impl std::fmt::Debug for Unlock<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Never => "Unlock::Never",
            Self::Ask(_) => "Unlock::Ask",
        })
    }
}

/// Why a secret could not be decrypted.
///
/// Each message is a sentence a blocked row can carry as it is: what is wrong,
/// and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// Nothing is at the identity path.
    #[error(
        "there is no identity at {identity} to decrypt it with; set `identity` under [secrets] \
         in local.toml to the age or ssh key this secret is encrypted to"
    )]
    NoIdentity {
        /// The identity, spelled portably.
        identity: String,
    },
    /// The identity path could not be read, or is not a regular file.
    #[error("the identity {identity} could not be read: {reason}")]
    Unreadable {
        /// The identity, spelled portably.
        identity: String,
        /// Why.
        reason: String,
    },
    /// The identity file is neither an age identity file nor an ssh private
    /// key age can use.
    #[error(
        "the identity {identity} is neither an age identity nor an ssh private key age can \
         decrypt with; set `identity` under [secrets] in local.toml to one that is"
    )]
    NotAnIdentity {
        /// The identity, spelled portably.
        identity: String,
    },
    /// The identity is protected by a passphrase and none was given: nothing
    /// may ask for it, or the question asked was cancelled.
    #[error(
        "the identity {identity} is locked by a passphrase and none was given; set `identity` \
         under [secrets] in local.toml to a key without a passphrase that this secret is \
         encrypted to"
    )]
    Locked {
        /// The identity, spelled portably.
        identity: String,
    },
    /// The passphrase given did not unlock the identity.
    #[error("the passphrase given for {identity} did not unlock it")]
    WrongPassphrase {
        /// The identity, spelled portably.
        identity: String,
    },
    /// The secret's body is not an age file.
    #[error("the secret is not an age file: {reason}")]
    NotAgeFile {
        /// Why.
        reason: String,
    },
    /// The secret is encrypted with a passphrase rather than to recipients.
    #[error(
        "the secret is encrypted with a passphrase rather than to a recipient, and bx decrypts \
         with an identity only; re-encrypt it to the recipients under [secrets]"
    )]
    PassphraseEncrypted,
    /// The identity is not one of the secret's recipients.
    #[error(
        "the identity {identity} is not one this secret is encrypted to; re-encrypt it to that \
         identity's recipient, or set `identity` under [secrets] in local.toml to one it is \
         encrypted to"
    )]
    NoMatchingKey {
        /// The identity, spelled portably.
        identity: String,
    },
    /// The age file is damaged.
    #[error("the secret could not be decrypted: {reason}")]
    Corrupt {
        /// Why.
        reason: String,
    },
}

/// Decrypt `ciphertext` with the identity at `identity`.
///
/// `shown` is the identity as the user spells it, for messages and for the
/// passphrase question. The ciphertext may be binary or armored.
///
/// # Errors
///
/// A [`Refusal`] naming what stopped it. Nothing here is fatal to a run: a
/// refused secret is one blocked target, and the rest of the plan stands.
pub fn decrypt(
    ciphertext: &[u8],
    identity: &Path,
    shown: &str,
    unlock: Unlock<'_>,
) -> Result<Vec<u8>, Refusal> {
    // The ciphertext's format is judged before the identity is unlocked, so a
    // body that is not an age file, or is passphrase-encrypted, costs nobody a
    // passphrase. Whether the identity is one of its recipients is learned
    // only by trying its keys, after unlocking: a locked identity is asked for
    // even on a secret encrypted to another recipient.
    let decryptor = Decryptor::new_buffered(ArmoredReader::new(ciphertext)).map_err(|error| {
        Refusal::NotAgeFile {
            reason: error.to_string(),
        }
    })?;
    if decryptor.is_scrypt() {
        return Err(Refusal::PassphraseEncrypted);
    }

    let keys = unlocked(load(identity, shown)?, shown, unlock)?;
    let mut reader = decryptor
        .decrypt(keys.iter().map(|key| key.as_ref() as &dyn age::Identity))
        .map_err(|error| match error {
            DecryptError::NoMatchingKeys => Refusal::NoMatchingKey {
                identity: shown.to_string(),
            },
            other => Refusal::Corrupt {
                reason: other.to_string(),
            },
        })?;
    let mut plaintext = Vec::new();
    reader
        .read_to_end(&mut plaintext)
        .map_err(|error| Refusal::Corrupt {
            reason: error.to_string(),
        })?;
    Ok(plaintext)
}

/// The keys an identity file holds.
type Keys = Vec<Box<dyn age::Identity>>;

/// An identity file, read.
enum Loaded {
    /// Usable as it is.
    Ready(Keys),
    /// An ssh key behind a passphrase.
    LockedSsh(Box<age::ssh::EncryptedKey>),
    /// An age identity file encrypted with a passphrase: the whole file.
    LockedAge(Vec<u8>),
}

/// Read the identity at `path` and say what it is.
fn load(path: &Path, shown: &str) -> Result<Loaded, Refusal> {
    let unreadable = |reason: String| Refusal::Unreadable {
        identity: shown.to_string(),
        reason,
    };
    // Followed through a link, since `~/.ssh/id_ed25519` is often one. A FIFO
    // or a device would block the read or never end it.
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(Refusal::NoIdentity {
                identity: shown.to_string(),
            });
        }
        Err(error) => return Err(unreadable(error.to_string())),
    };
    if !meta.is_file() {
        return Err(unreadable("it is not a regular file".to_string()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(IDENTITY_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|error| unreadable(error.to_string()))?;
    if bytes.len() as u64 > IDENTITY_LIMIT {
        return Err(Refusal::NotAnIdentity {
            identity: shown.to_string(),
        });
    }
    classify(bytes, shown)
}

/// What an identity file's bytes are.
fn classify(bytes: Vec<u8>, shown: &str) -> Result<Loaded, Refusal> {
    let not_one = || Refusal::NotAnIdentity {
        identity: shown.to_string(),
    };
    let text = String::from_utf8_lossy(&bytes);
    let head = text.trim_start();

    if head.starts_with(AGE_HEADER) || head.starts_with(AGE_ARMOR) {
        return Ok(Loaded::LockedAge(bytes));
    }
    if head.starts_with("-----BEGIN") {
        let key = age::ssh::Identity::from_buffer(BufReader::new(&bytes[..]), None)
            .map_err(|_| not_one())?;
        return match key {
            age::ssh::Identity::Encrypted(key) => Ok(Loaded::LockedSsh(Box::new(key))),
            age::ssh::Identity::Unencrypted(key) => Ok(Loaded::Ready(vec![Box::new(
                age::ssh::Identity::Unencrypted(key),
            )])),
            age::ssh::Identity::Unsupported(_) => Err(not_one()),
        };
    }
    age_keys(&text).ok_or_else(not_one)
}

/// The keys of a plain age identity file, or `None` when it is not one.
///
/// age's own parser, [`age::IdentityFile`], reads it: every line that is not
/// blank and not a `#` comment must be a key, so a file with one bad line is
/// not an identity file with one key fewer. Two things are bx's on top of it.
/// Each line is trimmed first, so whitespace around a key or a comment, which
/// age refuses, is accepted as bx always has, and `text` arrives already
/// lossily decoded, so a stray byte in a comment costs nothing. And a file with
/// no key at all, which age reads as zero identities, is not one. Plugin lines
/// are refused, since bx builds age without plugins. age's error names the
/// line it stopped at and is dropped here: nothing of the file is shown.
fn age_keys(text: &str) -> Option<Loaded> {
    let trimmed: String = text
        .lines()
        .map(str::trim)
        .flat_map(|line| [line, "\n"])
        .collect();
    let keys: Keys = age::IdentityFile::from_buffer(trimmed.as_bytes())
        .ok()?
        .into_identities()
        .ok()?
        .into_iter()
        .map(|key| key as Box<dyn age::Identity>)
        .collect();
    (!keys.is_empty()).then_some(Loaded::Ready(keys))
}

/// The keys of `loaded`, unlocking it when `unlock` allows.
fn unlocked(loaded: Loaded, shown: &str, unlock: Unlock<'_>) -> Result<Keys, Refusal> {
    let locked = || Refusal::Locked {
        identity: shown.to_string(),
    };
    let wrong = || Refusal::WrongPassphrase {
        identity: shown.to_string(),
    };
    let ask = |unlock: Unlock<'_>| match unlock {
        Unlock::Never => None,
        Unlock::Ask(ask) => ask(shown),
    };
    match loaded {
        Loaded::Ready(keys) => Ok(keys),
        Loaded::LockedSsh(key) => {
            let passphrase = ask(unlock).ok_or_else(locked)?;
            let key = key.decrypt(passphrase).map_err(|_| wrong())?;
            Ok(vec![Box::new(age::ssh::Identity::Unencrypted(key))])
        }
        Loaded::LockedAge(bytes) => {
            let passphrase = ask(unlock).ok_or_else(locked)?;
            let not_one = || Refusal::NotAnIdentity {
                identity: shown.to_string(),
            };
            let decryptor =
                Decryptor::new_buffered(ArmoredReader::new(&bytes[..])).map_err(|_| not_one())?;
            let key = age::scrypt::Identity::new(passphrase);
            let mut reader = decryptor
                .decrypt(std::iter::once(&key as &dyn age::Identity))
                .map_err(|_| wrong())?;
            let mut plain = Vec::new();
            reader.read_to_end(&mut plain).map_err(|_| wrong())?;
            match age_keys(&String::from_utf8_lossy(&plain)) {
                Some(Loaded::Ready(keys)) => Ok(keys),
                _ => Err(not_one()),
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write as _;

    use super::*;
    use crate::testing::guarded_home;

    /// A throwaway ssh ed25519 key made for these tests and nothing else. It
    /// protects nothing: it is a fixture, like the keys in age's own tests.
    pub(crate) const SSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACAdOKhwq8c9E7HZ+6YBJV3iQ3FyYZLVtxrfmFmOB3NBQwAAAJCD70E1g+9B
NQAAAAtzc2gtZWQyNTUxOQAAACAdOKhwq8c9E7HZ+6YBJV3iQ3FyYZLVtxrfmFmOB3NBQw
AAAECe7hPMPbK9Vucg7rOKN7vZVFzbC3nzCuhYbyKghcDRjR04qHCrxz0Tsdn7pgElXeJD
cXJhktW3Gt+YWY4Hc0FDAAAAB2J4LXRlc3QBAgMEBQY=
-----END OPENSSH PRIVATE KEY-----
";
    /// [`SSH_KEY`]'s public half.
    pub(crate) const SSH_PUB: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB04qHCrxz0Tsdn7pgElXeJDcXJhktW3Gt+YWY4Hc0FD bx-test";

    /// A throwaway ssh ed25519 key locked with [`LOCKED_PASSPHRASE`], at one
    /// bcrypt round so unlocking it costs a test nothing.
    pub(crate) const LOCKED_SSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABCLiMjN9p
zBVOXG/inwQBp9AAAAAQAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIPlYyLQduJzzIg/6
DL5hn0qoAxJah5O+elpI/PN1ym3hAAAAoCGhQmLuDgzXdPxOuYxHocs12jvH8RkwBn108b
gYZMGvFd5c7i38dqIZIF7iYjY+M48H1g3/qckF7bW2VyJTUx1y/AoU5WHIrkFri1Y6x5sK
BI1kUR4n+pcfByz6lbofkpMFveB7fFGnx7+8QdkojoRf1kjs4cQ4HGhAW20awDKusSvxYc
ffxbALZN3JpDBBEk8TeZk55mo+jjJlOtAf63Q=
-----END OPENSSH PRIVATE KEY-----
";
    /// [`LOCKED_SSH_KEY`]'s public half.
    pub(crate) const LOCKED_SSH_PUB: &str = "ssh-ed25519 \
        AAAAC3NzaC1lZDI1NTE5AAAAIPlYyLQduJzzIg/6DL5hn0qoAxJah5O+elpI/PN1ym3h bx-test-locked";
    /// What unlocks [`LOCKED_SSH_KEY`].
    pub(crate) const LOCKED_PASSPHRASE: &str = "correct horse";

    /// A fresh X25519 age identity, the kind `age-keygen` has always made.
    #[expect(
        deprecated,
        reason = "age prefers its post-quantum identities; users' existing X25519 ones stay readable"
    )]
    pub(crate) fn x25519_identity() -> age::x25519::Identity {
        age::x25519::Identity::generate()
    }

    /// `plaintext` encrypted to the recipient spelled `recipient`, which is an
    /// `age1…` recipient or an ssh public key.
    #[expect(
        deprecated,
        reason = "age prefers its post-quantum recipients; users' existing X25519 and ssh ones stay accepted"
    )]
    pub(crate) fn encrypt_to(recipient: &str, plaintext: &[u8]) -> Vec<u8> {
        let recipient: Box<dyn age::Recipient> = match recipient.parse::<age::x25519::Recipient>() {
            Ok(age) => Box::new(age),
            Err(_) => Box::new(
                recipient
                    .parse::<age::ssh::Recipient>()
                    .expect("an age or ssh recipient"),
            ),
        };
        let encryptor = age::Encryptor::with_recipients(std::iter::once(recipient.as_ref()))
            .expect("a recipient");
        let mut out = Vec::new();
        let mut writer = encryptor.wrap_output(&mut out).expect("the output");
        writer.write_all(plaintext).expect("the plaintext");
        writer.finish().expect("the stream");
        out
    }

    /// `ciphertext` in age's armored form.
    fn armored(ciphertext: &[u8]) -> Vec<u8> {
        use age::armor::{ArmoredWriter, Format};
        let mut out = Vec::new();
        let mut writer = ArmoredWriter::wrap_output(&mut out, Format::AsciiArmor).expect("armor");
        writer.write_all(ciphertext).expect("write");
        writer.finish().expect("finish");
        out
    }

    /// `text` encrypted with `passphrase`, cheaply.
    fn passphrase_encrypted(text: &[u8], passphrase: &str) -> Vec<u8> {
        let mut recipient = age::scrypt::Recipient::new(passphrase.into());
        recipient.set_work_factor(2);
        let encryptor =
            age::Encryptor::with_recipients(std::iter::once(&recipient as _)).expect("a recipient");
        let mut out = Vec::new();
        let mut writer = encryptor.wrap_output(&mut out).expect("the output");
        writer.write_all(text).expect("the text");
        writer.finish().expect("the stream");
        out
    }

    fn never(ciphertext: &[u8], identity: &Path) -> Result<Vec<u8>, Refusal> {
        decrypt(ciphertext, identity, "~/id", Unlock::Never)
    }

    fn asking(
        ciphertext: &[u8],
        identity: &Path,
        answer: Option<&str>,
    ) -> Result<Vec<u8>, Refusal> {
        let mut asked = Vec::new();
        let result = decrypt(
            ciphertext,
            identity,
            "~/id",
            Unlock::Ask(&mut |shown| {
                asked.push(shown.to_string());
                answer.map(Passphrase::from)
            }),
        );
        assert_eq!(asked, ["~/id"], "asked once, naming the identity");
        result
    }

    #[test]
    fn an_age_identity_decrypts_binary_and_armored_secrets() {
        let home = guarded_home();
        let key = x25519_identity();
        let file = home.write(
            "id",
            &format!(
                "# created by age-keygen\n\n{}\n",
                age::secrecy::ExposeSecret::expose_secret(&key.to_string())
            ),
        );
        let ciphertext = encrypt_to(&key.to_public().to_string(), b"token\n");

        assert_eq!(never(&ciphertext, &file).expect("binary"), b"token\n");
        assert_eq!(
            never(&armored(&ciphertext), &file).expect("armored"),
            b"token\n"
        );
    }

    #[test]
    fn an_identity_file_with_two_keys_decrypts_a_secret_for_the_second() {
        let home = guarded_home();
        let first = x25519_identity();
        let second = x25519_identity();
        let spelled = |key: &age::x25519::Identity| {
            age::secrecy::ExposeSecret::expose_secret(&key.to_string()).to_string()
        };
        let file = home.write(
            "id",
            &format!(
                "# first\n{}\n# second\n{}\n",
                spelled(&first),
                spelled(&second)
            ),
        );
        let ciphertext = encrypt_to(&second.to_public().to_string(), b"second\n");

        assert_eq!(never(&ciphertext, &file).as_deref(), Ok(&b"second\n"[..]));
    }

    #[test]
    fn an_unlocked_ssh_key_decrypts_without_asking() {
        let home = guarded_home();
        let file = home.write("id", SSH_KEY);
        let ciphertext = encrypt_to(SSH_PUB, b"ssh\n");

        assert_eq!(never(&ciphertext, &file).expect("decrypts"), b"ssh\n");
        let mut ask = |_: &str| -> Option<Passphrase> { panic!("an unlocked key was asked for") };
        assert_eq!(
            decrypt(&ciphertext, &file, "~/id", Unlock::Ask(&mut ask)).expect("decrypts"),
            b"ssh\n"
        );
    }

    /// A throwaway 2048-bit ssh RSA key made for these tests and nothing else.
    const RSA_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAABFwAAAAdzc2gtcn
NhAAAAAwEAAQAAAQEA5sX83PY5wk/+LxV6C+VRW5mU7bknDn/sA1+SYoNJurufkXXVRcLB
29MZsfv70c6KkgOtBY/1jK+qKzJzHhgiEQ8sIXBLoB7nkgEeUW9tuboFJ1TxXnnxDHy+OO
RRZcSsEmZWiIOiVrPVBoR0q6uPvIZZL5uHFYkHJXnarNxpOfl6NN30i65QKmgrVyxGTFWq
vB48/PgzHuQ59R19vOeAndS7YFX19xH7r1lDDT9FVqb+/69rDJknMRrvERa5O9Oy2rfDxP
GEHeRszSgvw37xvk+O/0GOYjdNHshC2jUuVXAILtk2yvYAZW7NyiQuw0wPbwdC/JlWEsxW
h4I95y9BowAAA8jirstC4q7LQgAAAAdzc2gtcnNhAAABAQDmxfzc9jnCT/4vFXoL5VFbmZ
TtuScOf+wDX5Jig0m6u5+RddVFwsHb0xmx+/vRzoqSA60Fj/WMr6orMnMeGCIRDywhcEug
HueSAR5Rb225ugUnVPFeefEMfL445FFlxKwSZlaIg6JWs9UGhHSrq4+8hlkvm4cViQcled
qs3Gk5+Xo03fSLrlAqaCtXLEZMVaq8Hjz8+DMe5Dn1HX2854Cd1LtgVfX3EfuvWUMNP0VW
pv7/r2sMmScxGu8RFrk707Lat8PE8YQd5GzNKC/DfvG+T47/QY5iN00eyELaNS5VcAgu2T
bK9gBlbs3KJC7DTA9vB0L8mVYSzFaHgj3nL0GjAAAAAwEAAQAAAQAImS2OkWazMeYkx0uT
VY7Tog7K/Aro/uTXy//5HK7VaXfiDxO3CYZ4lCPRHl7nwSbSQZcjmGq2kbWo7gnHqsWGK4
cM6JFgx2tVuiXw3yfQSOPimccef95L2qVUcFQEvdsIGnkJ6sGp3QHIauH/+CCfDnBp64UR
IoMPfJFPFIKf2XTQ3wi7pKIYdeTP72Gj3MfBDgcxiELGYMWz2thaYm6VlM8pRYo8GpoeGR
aQn10aGR0zYkmVOdRdXl+1H5lfhRyD6QJXpYDpjvQOPA77yFrEeQ9CC7/j/4dAPm2SMqoB
oiC/k0s+VGMlZlGf+o1Q05arn1GOo3B7H+NAJxtWtMatAAAAgQC4N2Gl2PBidcLp5ORlRx
VPgUc7biSrvkXrHEyE7KY+kYMXOhEcupVf8FAlVQ3Cc3liLakd2Fk6olAvDVOLfAALWOXC
fJihEnbkCKBrs3ellGQADN/eL9xTmcjtje8yRlRTqpYR3w0rSPoneyBHrTKTE0UdIOz5Tm
R+694ZDWbuygAAAIEA+bXJDtjhmq+WTaALEHB8ykKfmM+jRylsjKOaEUQFtwK3uNg7ZCi2
C6S7dfYDrip6Dq2LnFATF5ef8daWjrDyf1GPrR+o6NnV8leUMdtUYuazfelAAUrKy4Ov5Q
Qu3njjXX0f7Xt5NHdBl2l9Wk8WJafT6EXixtlv/Qtaz5lQz8UAAACBAOyWF5PD9HPyBezU
hE+AWSugbixJfGEDymMCTWRpEuP4unzsSqM/KnKh+5SK9x/aHb2dItmadcisJtkBwB5Vbk
a8j2qAL8nTUOZIw8sKo/BpyonrbE036kCYLQWVR3urriho/u+kex8o/r+iI+PF8V25yEb0
vk4YPsxHnAxIFzpHAAAAC2J4LXRlc3QtcnNhAQIDBAUGBw==
-----END OPENSSH PRIVATE KEY-----
";
    /// [`RSA_KEY`]'s public half.
    const RSA_PUB: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQDmxfzc9jnCT/4vFXoL5VFbmZTtuScOf+wDX5Jig0m6u5+RddVFwsHb0xmx+/vRzoqSA60Fj/WMr6orMnMeGCIRDywhcEugHueSAR5Rb225ugUnVPFeefEMfL445FFlxKwSZlaIg6JWs9UGhHSrq4+8hlkvm4cViQcledqs3Gk5+Xo03fSLrlAqaCtXLEZMVaq8Hjz8+DMe5Dn1HX2854Cd1LtgVfX3EfuvWUMNP0VWpv7/r2sMmScxGu8RFrk707Lat8PE8YQd5GzNKC/DfvG+T47/QY5iN00eyELaNS5VcAgu2TbK9gBlbs3KJC7DTA9vB0L8mVYSzFaHgj3nL0Gj bx-test-rsa";

    #[test]
    fn an_ssh_rsa_key_decrypts_a_secret() {
        let home = guarded_home();
        let file = home.write("id", RSA_KEY);
        let ciphertext = encrypt_to(RSA_PUB, b"rsa\n");

        assert_eq!(never(&ciphertext, &file).expect("decrypts"), b"rsa\n");
    }

    #[test]
    fn a_locked_ssh_key_is_refused_unless_asking_is_allowed() {
        let home = guarded_home();
        let file = home.write("id", LOCKED_SSH_KEY);
        let ciphertext = encrypt_to(LOCKED_SSH_PUB, b"locked\n");

        let refused = never(&ciphertext, &file).expect_err("never asks");
        assert_eq!(
            refused,
            Refusal::Locked {
                identity: "~/id".to_string()
            }
        );
        assert!(refused.to_string().contains("none was given"), "{refused}");
        assert!(
            !refused.to_string().contains("bx "),
            "names no command: {refused}"
        );
        assert!(
            refused.to_string().contains("local.toml"),
            "names the fix: {refused}"
        );

        assert_eq!(
            asking(&ciphertext, &file, None),
            Err(Refusal::Locked {
                identity: "~/id".to_string()
            }),
            "no answer is no passphrase"
        );
        assert_eq!(
            asking(&ciphertext, &file, Some("wrong")),
            Err(Refusal::WrongPassphrase {
                identity: "~/id".to_string()
            })
        );
        assert_eq!(
            asking(&ciphertext, &file, Some(LOCKED_PASSPHRASE)).expect("unlocked"),
            b"locked\n"
        );
    }

    #[test]
    fn a_passphrase_encrypted_age_identity_is_locked_too() {
        let home = guarded_home();
        let key = x25519_identity();
        let secret = age::secrecy::ExposeSecret::expose_secret(&key.to_string()).to_string();
        let locked = passphrase_encrypted(format!("{secret}\n").as_bytes(), "pass");
        let file = home.child("id");
        std::fs::write(&file, armored(&locked)).expect("the identity");
        let ciphertext = encrypt_to(&key.to_public().to_string(), b"age\n");

        assert!(matches!(
            never(&ciphertext, &file),
            Err(Refusal::Locked { .. })
        ));
        assert!(matches!(
            asking(&ciphertext, &file, Some("nope")),
            Err(Refusal::WrongPassphrase { .. })
        ));
        assert_eq!(
            asking(&ciphertext, &file, Some("pass")).expect("unlocked"),
            b"age\n"
        );

        // Unlocked, but what it held is not an identity.
        std::fs::write(&file, passphrase_encrypted(b"not a key\n", "pass")).expect("rewrite");
        assert!(matches!(
            asking(&ciphertext, &file, Some("pass")),
            Err(Refusal::NotAnIdentity { .. })
        ));
    }

    #[test]
    fn an_age_identity_file_is_read_alike_plain_and_passphrase_encrypted() {
        let home = guarded_home();
        let key = x25519_identity();
        let secret = age::secrecy::ExposeSecret::expose_secret(&key.to_string()).to_string();
        let ciphertext = encrypt_to(&key.to_public().to_string(), b"age\n");
        let bytes = |text: String| text.into_bytes();
        // (name, file bytes, whether it is an identity file)
        let cases: [(&str, Vec<u8>, bool); 10] = [
            ("a comment then the key", bytes(format!("# c\n{secret}\n")), true),
            ("crlf line endings", bytes(format!("# c\r\n{secret}\r\n")), true),
            ("a trailing space", bytes(format!("{secret} \n")), true),
            ("a leading tab", bytes(format!("\t{secret}\n")), true),
            ("a whitespace-only line", bytes(format!("  \t\n{secret}\n")), true),
            ("an indented comment", bytes(format!("  # c\n{secret}\n")), true),
            (
                "a comment that is not utf-8",
                [b"# \xff\n".as_slice(), secret.as_bytes(), b"\n"].concat(),
                true,
            ),
            ("empty", Vec::new(), false),
            ("comments only", b"# one\n\n# two\n".to_vec(), false),
            (
                "a plugin identity",
                b"AGE-PLUGIN-EXAMPLE-1QYQSZQGPQYQSZQGPQYQSZQGPQYQSZQGPQYQSZQGPQYQSZQGPQYQSZQGPQYQSZ\n"
                    .to_vec(),
                false,
            ),
        ];
        for (name, text, identity) in cases {
            let plain = home.child(format!("{name}.txt"));
            std::fs::write(&plain, &text).expect("the plain identity");
            let locked = home.child(format!("{name}.age"));
            std::fs::write(&locked, passphrase_encrypted(&text, "pass"))
                .expect("the passphrase-encrypted identity");
            let outcomes = [
                ("plain", never(&ciphertext, &plain)),
                ("passphrase", asking(&ciphertext, &locked, Some("pass"))),
            ];
            for (kind, outcome) in outcomes {
                if identity {
                    assert_eq!(outcome.as_deref(), Ok(&b"age\n"[..]), "{name}, {kind}");
                } else {
                    assert!(
                        matches!(outcome, Err(Refusal::NotAnIdentity { .. })),
                        "{name}, {kind}: {outcome:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_missing_identity_names_the_fix() {
        let home = guarded_home();
        let refused = never(&encrypt_to(SSH_PUB, b"x"), &home.child("absent")).expect_err("none");
        assert_eq!(
            refused,
            Refusal::NoIdentity {
                identity: "~/id".to_string()
            }
        );
        assert!(
            refused.to_string().contains("`identity` under [secrets]"),
            "{refused}"
        );
    }

    #[test]
    fn an_identity_that_is_not_a_regular_file_is_not_read() {
        let home = guarded_home();
        std::fs::create_dir(home.child("dir")).expect("a directory");
        assert!(matches!(
            never(&encrypt_to(SSH_PUB, b"x"), &home.child("dir")),
            Err(Refusal::Unreadable { .. })
        ));
    }

    #[test]
    fn a_file_that_is_no_identity_is_refused() {
        let home = guarded_home();
        let ciphertext = encrypt_to(SSH_PUB, b"x");
        let cases: [(&str, String); 5] = [
            ("empty", String::new()),
            ("comments", "# nothing here\n\n".to_string()),
            ("prose", "hello\n".to_string()),
            (
                "a bad line after a key",
                format!(
                    "{}\nnot a key\n",
                    age::secrecy::ExposeSecret::expose_secret(&x25519_identity().to_string())
                ),
            ),
            (
                "a mangled ssh key",
                "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n"
                    .to_string(),
            ),
        ];
        for (name, text) in cases {
            let file = home.write(name, &text);
            assert!(
                matches!(
                    never(&ciphertext, &file),
                    Err(Refusal::NotAnIdentity { .. })
                ),
                "{name}"
            );
        }

        let huge = home.child("huge");
        std::fs::write(
            &huge,
            vec![b'#'; usize::try_from(IDENTITY_LIMIT).expect("fits") + 1],
        )
        .expect("a huge file");
        assert!(matches!(
            never(&ciphertext, &huge),
            Err(Refusal::NotAnIdentity { .. })
        ));
    }

    #[test]
    fn an_identity_is_read_up_to_the_limit_and_refused_one_byte_past_it() {
        let home = guarded_home();
        let ciphertext = encrypt_to(SSH_PUB, b"x");
        let file = home.child("id");
        // An age identity's header, padded out: classified as one, and
        // locked, for as long as the whole of it was read.
        let padded = |len: usize| {
            let mut bytes = AGE_HEADER.as_bytes().to_vec();
            bytes.resize(len, b'\n');
            bytes
        };
        let limit = usize::try_from(IDENTITY_LIMIT).expect("fits");
        // A few kilobytes, as an identity file is, whatever the limit says.
        for len in [4 * 1024, limit] {
            std::fs::write(&file, padded(len)).expect("the identity");
            assert!(
                matches!(never(&ciphertext, &file), Err(Refusal::Locked { .. })),
                "{len} bytes"
            );
        }
        std::fs::write(&file, padded(limit + 1)).expect("one byte over");
        assert!(matches!(
            never(&ciphertext, &file),
            Err(Refusal::NotAnIdentity { .. })
        ));
    }

    /// An ecdsa key, which age reads and cannot use: age's own test fixture,
    /// protecting nothing.
    const ECDSA_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAaAAAABNlY2RzYS
1zaGEyLW5pc3RwMjU2AAAACG5pc3RwMjU2AAAAQQQQ0odKVFtwOmuCl6RXfwzExGs9dP9a
V9H5xAfETILMd7sLFgqyOxz1FA84EZV0vKdW5c0HPB7/JxQw0vFmNSWeAAAAqGOGFFJjhh
RSAAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBBDSh0pUW3A6a4KX
pFd/DMTEaz10/1pX0fnEB8RMgsx3uwsWCrI7HPUUDzgRlXS8p1blzQc8Hv8nFDDS8WY1JZ
4AAAAgBQ5LA+stpdk3TYwB/4xhiOaDHzxaacv+u47ciigD8bQAAAAKc3RyNGRAY3ViZQEC
AwQFBg==
-----END OPENSSH PRIVATE KEY-----
";

    /// A passphrase-locked PEM key, which age refuses to unlock. Only its
    /// header is read, so the body is filler.
    const LOCKED_PEM_KEY: &str = "-----BEGIN RSA PRIVATE KEY-----
Proc-Type: 4,ENCRYPTED
DEK-Info: AES-128-CBC,00000000000000000000000000000000

AAAA
-----END RSA PRIVATE KEY-----
";

    #[test]
    fn an_ssh_key_age_cannot_use_is_refused_as_no_identity() {
        let home = guarded_home();
        let ciphertext = encrypt_to(SSH_PUB, b"x");
        for (name, text) in [("ecdsa", ECDSA_KEY), ("locked pem", LOCKED_PEM_KEY)] {
            // The premise: age reads the key and says it cannot use it, rather
            // than failing to parse it.
            assert!(
                matches!(
                    age::ssh::Identity::from_buffer(BufReader::new(text.as_bytes()), None),
                    Ok(age::ssh::Identity::Unsupported(_))
                ),
                "{name}"
            );
            let file = home.write(name, text);
            assert!(
                matches!(
                    never(&ciphertext, &file),
                    Err(Refusal::NotAnIdentity { .. })
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn an_identity_whose_path_cannot_be_looked_at_is_unreadable_not_missing() {
        // A regular file where a directory is expected: `ENOTDIR`, not
        // `ENOENT`, so the identity is not merely absent.
        let home = guarded_home();
        let file = home.write("file", "not a directory\n");
        let refused = never(&encrypt_to(SSH_PUB, b"x"), &file.join("id")).expect_err("refused");
        assert!(matches!(refused, Refusal::Unreadable { .. }), "{refused:?}");
    }

    #[test]
    fn a_secret_for_someone_else_names_the_identity() {
        let home = guarded_home();
        let file = home.write("id", SSH_KEY);
        let other = x25519_identity().to_public().to_string();

        let refused = never(&encrypt_to(&other, b"x"), &file).expect_err("not ours");
        assert_eq!(
            refused,
            Refusal::NoMatchingKey {
                identity: "~/id".to_string()
            }
        );
    }

    #[test]
    fn a_body_that_is_not_an_age_file_is_refused_before_anything_is_asked() {
        let home = guarded_home();
        let file = home.write("id", LOCKED_SSH_KEY);
        let mut ask = |_: &str| -> Option<Passphrase> { panic!("asked for a hopeless secret") };

        assert!(matches!(
            decrypt(b"plain text\n", &file, "~/id", Unlock::Ask(&mut ask)),
            Err(Refusal::NotAgeFile { .. })
        ));
        assert_eq!(
            decrypt(
                &passphrase_encrypted(b"x", "p"),
                &file,
                "~/id",
                Unlock::Ask(&mut ask)
            ),
            Err(Refusal::PassphraseEncrypted)
        );
    }

    #[test]
    fn a_truncated_secret_is_corrupt() {
        let home = guarded_home();
        let file = home.write("id", SSH_KEY);
        let mut ciphertext = encrypt_to(SSH_PUB, &[b'x'; 200]);
        ciphertext.truncate(ciphertext.len() - 20);

        assert!(matches!(
            never(&ciphertext, &file),
            Err(Refusal::Corrupt { .. })
        ));
    }

    #[test]
    fn unlock_debug_names_the_variant_and_never_a_passphrase() {
        let mut ask = |_: &str| None;
        assert_eq!(format!("{:?}", Unlock::Never), "Unlock::Never");
        assert_eq!(format!("{:?}", Unlock::Ask(&mut ask)), "Unlock::Ask");
    }
}
