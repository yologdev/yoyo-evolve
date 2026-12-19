//! TLS CA-environment pre-flight (#1138, fixed upstream in yoagent 0.27.1).
//!
//! On Linux-like targets reqwest's TLS verifier (rustls-platform-verifier)
//! builds its trust store from `rustls_native_certs::load_native_certs()`. When
//! `SSL_CERT_FILE` or `SSL_CERT_DIR` is set, that loader reads ONLY those paths
//! (not the system store), and if they yield zero certificates the HTTP client
//! cannot be built. Before yoagent 0.27.1 that was a `reqwest::Client::new()`
//! panic inside a tokio worker: a backtrace line, `(reply cut off: ...)`,
//! exit 1, and no word about which variable was wrong. Even an `http://` base
//! URL hit it: the client builds its TLS config whether or not it will use it.
//!
//! **Fixed upstream in yoagent 0.27.1** (yologdev/yoagent#427): every provider
//! now returns `ProviderError::Other` instead of panicking. Measured on the
//! built binary with this pre-flight bypassed (Day 250, `SSL_CERT_FILE=/dev/null
//! yoyo -p hi`, dead `http://` base URL and the real Anthropic URL alike), no
//! panic, exit 1, and on stderr:
//!
//! ```text
//! error: cannot build the HTTP client (builder error: unexpected error: No CA
//! certificates were loaded from the system). Usually the CA certificates:
//! SSL_CERT_FILE / SSL_CERT_DIR, if set, must name PEM certificates (a file, or
//! directories of them) that load; if neither is set, install the system's CA
//! bundle (e.g. ca-certificates) or point SSL_CERT_FILE at one.
//! API error with no fallback configured. Exiting.
//! ```
//!
//! **This module stays (#1142 step 4), for two reasons yoagent's message
//! cannot cover.** (1) *When:* yoagent builds the client per provider request
//! (`provider::http_client()`), so in the REPL its error arrives only after the
//! user has typed and sent a first turn; this pre-flight refuses at startup,
//! before the wizard, the banner or any prompt. (2) *What:* yoagent's message
//! names both variables conditionally ("Usually ... if set"), because it cannot
//! see which one is set or what is wrong with it; this one names the variable
//! that is set, its path and the problem (`SSL_CERT_FILE is "/dev/null", which
//! is empty`). With the panic gone, the cost of a miss here is small: a shape
//! this pre-flight lets through now gets yoagent's error, not a crash.
//!
//! **The decision is the loader's own outcome, not a re-implementation of it.**
//! [`loaded_cert_count`] calls the same `rustls-native-certs` crate the
//! verifier calls, on the same paths, and the refusal fires only when it loads
//! zero certificates — the exact condition of the failure. Measured on the built
//! binary (Day 249, yoagent 0.26, where that failure was a panic; since 0.27.1
//! the same rows get yoagent's error instead), every shape followed that rule:
//!
//! | env                                                   | outcome   |
//! |-------------------------------------------------------|-----------|
//! | `SSL_CERT_FILE` missing / empty / text, no PEM        | panic     |
//! | `SSL_CERT_FILE` = `""` / a directory / bad base64 PEM | panic     |
//! | `SSL_CERT_DIR` missing / empty / only non-PEM files   | panic     |
//! | `SSL_CERT_FILE` = system bundle                       | works     |
//! | bundle + garbage appended, or garbage + bundle        | works     |
//! | bad `SSL_CERT_FILE` + valid `SSL_CERT_DIR`            | works     |
//! | valid `SSL_CERT_FILE` + missing `SSL_CERT_DIR`        | works     |
//! | `SSL_CERT_DIR=missing:/etc/ssl/certs`                 | works     |
//! | `SSL_CERT_DIR=""`                                     | works     |
//!
//! So a mixed environment where any path loads a certificate is never refused.
//! The per-path wording ([`PathProblem`]) is only diagnosis for the message;
//! it never decides.
//!
//! Known gap, stated rather than implied: a PEM block whose base64 decodes but
//! is not a parsable X.509 certificate counts as loaded here, while the
//! verifier's `add_parsable_certificates` drops it. That shape is let through
//! here (never refuses a working env) and, since yoagent 0.27.1, gets
//! yoagent's "cannot build the HTTP client" error instead of a panic.
//!
//! On macOS, Windows and Android the verifier does not read these variables,
//! so the pre-flight is a no-op there: refusing would be a new bug.
//!
//! **No CA store at all (#1323).** With neither variable set and a system
//! store that loads nothing (a slim container without `ca-certificates`),
//! [`use_builtin_roots_if_needed`] hands Mozilla's roots (`webpki-root-certs`)
//! to `yoagent::tls::add_root_certificates` before any HTTP client is built,
//! and keeps a copy for yoyo's own clients ([`add_fallback_roots`]). Nothing
//! is written to disk and the environment is not touched (Day 290-293 wrote a
//! cache file and set `SSL_CERT_FILE`; superseded Day 294). A user's own
//! setting that loads nothing is never replaced ([`decide_ca_source`]).

#![cfg_attr(
    not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))),
    allow(dead_code)
)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::sanitize_for_display;

pub(crate) const ENV_CERT_FILE: &str = "SSL_CERT_FILE";
pub(crate) const ENV_CERT_DIR: &str = "SSL_CERT_DIR";

/// What is wrong with one configured path. Diagnosis only: by the time one of
/// these is rendered, the loader has already reported zero certificates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathProblem {
    /// The variable is set to the empty string.
    Blank,
    Missing,
    Empty,
    NoPem,
    WrongKind(&'static str),
    Unreadable(String),
}

impl PathProblem {
    fn describe(&self) -> String {
        match self {
            PathProblem::Blank => "which is not a path".to_string(),
            PathProblem::Missing => "which does not exist".to_string(),
            PathProblem::Empty => "which is empty".to_string(),
            PathProblem::NoPem => "which contains no PEM certificates".to_string(),
            PathProblem::WrongKind(what) => format!("which {what}"),
            PathProblem::Unreadable(e) => {
                format!("which could not be read ({})", sanitize_for_display(e))
            }
        }
    }
}

/// Read the two variables the way `rustls-native-certs` 0.8 does
/// (`CertPaths::from_env`): `SSL_CERT_FILE` counts as set even when it is the
/// empty string, and `SSL_CERT_DIR` is split on the platform path separator
/// with empty entries dropped (so `SSL_CERT_DIR=""` is the same as unset).
pub(crate) fn ca_paths_from(
    file: Option<OsString>,
    dir: Option<OsString>,
) -> (Option<PathBuf>, Vec<PathBuf>) {
    let file = file.map(PathBuf::from);
    let dirs = match dir {
        Some(d) => std::env::split_paths(&d)
            .filter(|p| !p.as_os_str().is_empty())
            .collect(),
        None => Vec::new(),
    };
    (file, dirs)
}

/// The pure decision + message. `certs_loaded` is what the real loader found
/// over `file` and `dirs`; the two closures describe a path for the message.
///
/// `None` when neither variable is in effect (the loader then reads the system
/// store, which this pre-flight does not judge) or when any certificate loaded.
pub(crate) fn ca_env_problem(
    file: Option<&Path>,
    dirs: &[PathBuf],
    certs_loaded: usize,
    file_problem: impl Fn(&Path) -> PathProblem,
    dir_problem: impl Fn(&Path) -> PathProblem,
) -> Option<String> {
    if (file.is_none() && dirs.is_empty()) || certs_loaded > 0 {
        return None;
    }
    let mut out = String::from(
        "error: no CA certificates could be loaded, so yoyo cannot open any HTTPS \
         connection (including to the model provider).\n",
    );
    if let Some(f) = file {
        let shown = sanitize_for_display(&f.to_string_lossy());
        let problem = file_problem(f);
        if problem == PathProblem::Blank {
            out.push_str(&format!("  {ENV_CERT_FILE} is set to an empty value.\n"));
        } else {
            out.push_str(&format!(
                "  {ENV_CERT_FILE} is \"{shown}\", {}.\n",
                problem.describe()
            ));
        }
    }
    for d in dirs {
        let shown = sanitize_for_display(&d.to_string_lossy());
        let label = if dirs.len() == 1 {
            format!("{ENV_CERT_DIR} is")
        } else {
            format!("{ENV_CERT_DIR} entry")
        };
        out.push_str(&format!(
            "  {label} \"{shown}\", {}.\n",
            dir_problem(d).describe()
        ));
    }
    let remedy = match (file.is_some(), !dirs.is_empty()) {
        (true, false) => format!("Point {ENV_CERT_FILE} at a PEM CA bundle, or unset it."),
        (false, true) => {
            format!("Point {ENV_CERT_DIR} at a directory of PEM CA certificates, or unset it.")
        }
        _ => format!(
            "Point {ENV_CERT_FILE} at a PEM CA bundle or {ENV_CERT_DIR} at a directory \
             of PEM CA certificates, or unset both."
        ),
    };
    out.push_str(&remedy);
    Some(out)
}

/// Describe a configured `SSL_CERT_FILE` path from the real filesystem.
pub(crate) fn fs_file_problem(p: &Path) -> PathProblem {
    if p.as_os_str().is_empty() {
        return PathProblem::Blank;
    }
    match std::fs::metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PathProblem::Missing,
        Err(e) => PathProblem::Unreadable(e.to_string()),
        Ok(m) if m.is_dir() => PathProblem::WrongKind("is a directory, not a file"),
        Ok(m) if m.len() == 0 => PathProblem::Empty,
        Ok(_) => match std::fs::File::open(p) {
            Err(e) => PathProblem::Unreadable(e.to_string()),
            Ok(_) => PathProblem::NoPem,
        },
    }
}

/// Describe one configured `SSL_CERT_DIR` entry from the real filesystem.
pub(crate) fn fs_dir_problem(p: &Path) -> PathProblem {
    match std::fs::metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PathProblem::Missing,
        Err(e) => PathProblem::Unreadable(e.to_string()),
        Ok(m) if !m.is_dir() => PathProblem::WrongKind("is not a directory"),
        Ok(_) => match std::fs::read_dir(p) {
            Err(e) => PathProblem::Unreadable(e.to_string()),
            Ok(mut rd) => {
                if rd.next().is_none() {
                    PathProblem::Empty
                } else {
                    PathProblem::NoPem
                }
            }
        },
    }
}

/// How many certificates the verifier's own loader finds on these paths.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub(crate) fn loaded_cert_count(file: Option<&Path>, dirs: &[PathBuf]) -> usize {
    let mut n = match file {
        Some(f) => rustls_native_certs::load_certs_from_paths(Some(f), None)
            .certs
            .len(),
        None => 0,
    };
    for d in dirs {
        n += rustls_native_certs::load_certs_from_paths(None, Some(d))
            .certs
            .len();
    }
    n
}

/// Run the pre-flight against the process environment. `Some(message)` means
/// building a provider client would fail (a panic before yoagent 0.27.1, an
/// error since); print it and exit 1.
pub(crate) fn preflight_ca_env() -> Option<String> {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    {
        let (file, dirs) = ca_paths_from(
            std::env::var_os(ENV_CERT_FILE),
            std::env::var_os(ENV_CERT_DIR),
        );
        if file.is_none() && dirs.is_empty() {
            return None;
        }
        let n = loaded_cert_count(file.as_deref(), &dirs);
        ca_env_problem(file.as_deref(), &dirs, n, fs_file_problem, fs_dir_problem)
    }
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    {
        None
    }
}

/// Where the CA certificates for this process come from (#1323).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaSource {
    /// The loader found certificates (system store, or the user's paths).
    System,
    /// Nothing loaded and the user configured nothing: use the built-in roots.
    BuiltIn,
    /// The user's `SSL_CERT_FILE` / `SSL_CERT_DIR` loads nothing: keep
    /// [`preflight_ca_env`]'s refusal, never silently swap in other roots.
    Refuse,
}

/// The #1323 decision. `native_count` is what `load_native_certs()` found;
/// `file_set` / `dir_set` must be read the way that loader reads them, which
/// [`ca_paths_from`] does: in rustls-native-certs 0.8.5 `src/lib.rs:200`
/// (`env::var_os(ENV_CERT_FILE).map(PathBuf::from)`) an EMPTY `SSL_CERT_FILE`
/// counts as set (and then loads nothing), while `src/lib.rs:205-208` drops
/// empty `SSL_CERT_DIR` entries, so `SSL_CERT_DIR=""` is unset and
/// `load_native_certs` (`src/lib.rs:121`) falls through to the system store.
pub(crate) fn decide_ca_source(native_count: usize, file_set: bool, dir_set: bool) -> CaSource {
    if native_count > 0 {
        CaSource::System
    } else if file_set || dir_set {
        CaSource::Refuse
    } else {
        CaSource::BuiltIn
    }
}

/// DER certificates as one PEM bundle: base64 at 64 columns per RFC 7468.
pub(crate) fn pem_bundle<C: AsRef<[u8]>>(certs: &[C]) -> String {
    use base64::Engine as _;
    let mut out = String::new();
    for der in certs {
        let b64 = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
        out.push_str("-----BEGIN CERTIFICATE-----\n");
        // base64 output is ASCII, so 64-byte chunks are valid UTF-8.
        for line in b64.as_bytes().chunks(64) {
            out.push_str(std::str::from_utf8(line).unwrap_or_default());
            out.push('\n');
        }
        out.push_str("-----END CERTIFICATE-----\n");
    }
    out
}

/// The built-in roots as one PEM text: Mozilla's list from
/// `webpki-root-certs`, which ships inside the binary.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub(crate) fn builtin_roots_pem() -> String {
    pem_bundle(webpki_root_certs::TLS_SERVER_ROOT_CERTS)
}

/// The built-in roots when the #1323 fallback was taken, for yoyo's own
/// `reqwest` clients ([`add_fallback_roots`]); unset otherwise. yoagent keeps
/// its own copy (`yoagent::tls::add_root_certificates`), which yoyo cannot read.
static FALLBACK_ROOTS: std::sync::OnceLock<Vec<reqwest::Certificate>> = std::sync::OnceLock::new();

/// `builder`, also trusting yoyo's built-in roots when the #1323 fallback was
/// taken; unchanged otherwise. Every `reqwest::Client` yoyo builds itself goes
/// through this, since yoagent's added roots reach only clients yoagent builds.
pub(crate) fn add_fallback_roots(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    with_roots(builder, FALLBACK_ROOTS.get().map(Vec::as_slice))
}

/// [`add_fallback_roots`] with the roots passed in, so a test can tell an
/// applied set from a skipped one without touching the process-wide state.
/// Merged beside the system store (`tls_certs_merge`), as yoagent does.
pub(crate) fn with_roots(
    builder: reqwest::ClientBuilder,
    roots: Option<&[reqwest::Certificate]>,
) -> reqwest::ClientBuilder {
    match roots {
        Some(r) if !r.is_empty() => builder.tls_certs_merge(r.to_vec()),
        _ => builder,
    }
}

/// The #1323 fallback once it has been chosen: hand `pem` to yoagent through
/// `add` (in production `yoagent::tls::add_root_certificates`, which every
/// HTTPS client yoagent builds afterwards reads) and parse yoyo's own copy for
/// [`add_fallback_roots`]. `Ok((note, roots))`: print the note. `Err(msg)`:
/// the roots could not be loaded; print it and exit 1. Nothing is written to
/// disk and no environment variable is set: the roots live in this process.
pub(crate) fn take_builtin_roots(
    pem: &str,
    add: impl FnOnce(&[u8]) -> Result<usize, String>,
) -> Result<(String, Vec<reqwest::Certificate>), String> {
    let failed = |why: String| {
        no_roots_error(&format!(
            "yoyo's built-in roots could not be loaded ({}).",
            sanitize_for_display(&why)
        ))
    };
    let roots =
        reqwest::Certificate::from_pem_bundle(pem.as_bytes()).map_err(|e| failed(e.to_string()))?;
    add(pem.as_bytes()).map_err(failed)?;
    Ok((
        "note: no CA certificates found on this system; using yoyo's built-in \
         Mozilla roots (set SSL_CERT_FILE to use your own)"
            .to_string(),
        roots,
    ))
}

/// The #1323 startup step; `main` calls it before the tokio runtime and before
/// any agent or MCP/OpenAPI client is built, since yoagent's added roots reach
/// only clients built afterwards. `Ok(Some(note))`: the built-in roots are now
/// trusted by yoagent's clients and yoyo's own; print the note. `Ok(None)`:
/// nothing to do (the system store loads, or the user's variables are judged
/// later by [`preflight_ca_env`]). `Err(msg)`: the fallback was needed and
/// failed; print it and exit 1.
///
/// Scope of the effect: this process's HTTPS clients only. Programs yoyo
/// starts (bash tool commands, hooks, MCP stdio servers, `/run`, `/bg`,
/// `notify_command`) keep the host's own trust, which on such a host is none:
/// yoyo does not hand its trust anchors to arbitrary programs, and a child
/// that needs certificates fails with its own error, as it would without
/// yoyo. (Until Day 294 this step set `SSL_CERT_FILE`, which they inherited.)
pub(crate) fn use_builtin_roots_if_needed() -> Result<Option<String>, String> {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    {
        let (file, dirs) = ca_paths_from(
            std::env::var_os(ENV_CERT_FILE),
            std::env::var_os(ENV_CERT_DIR),
        );
        // Only the empty-handed case needs a count: with a variable set the
        // answer is System or Refuse, and both mean "leave it to the pre-flight".
        if file.is_some() || !dirs.is_empty() {
            return Ok(None);
        }
        let count = rustls_native_certs::load_native_certs().certs.len();
        if decide_ca_source(count, false, false) != CaSource::BuiltIn {
            return Ok(None);
        }
        let (note, roots) = take_builtin_roots(&builtin_roots_pem(), |pem| {
            yoagent::tls::add_root_certificates(pem).map_err(|e| e.to_string())
        })?;
        let _ = FALLBACK_ROOTS.set(roots);
        Ok(Some(note))
    }
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    {
        Ok(None)
    }
}

/// The exit-1 message when there is no system store and the built-in roots
/// could not be used; `why` says what went wrong with them.
fn no_roots_error(why: &str) -> String {
    format!(
        "error: no CA certificates could be loaded, so yoyo cannot open any HTTPS \
         connection (including to the model provider).\n  \
         No system CA store was found, and {why}\n\
         Install the system's CA bundle (e.g. ca-certificates) or point \
         {ENV_CERT_FILE} at one."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_roots_only_when_nothing_loads_and_nothing_is_configured() {
        assert_eq!(decide_ca_source(0, false, false), CaSource::BuiltIn);
        // The owner's spec on #1323: a user's setting that loads nothing
        // keeps today's refusal; we never swap our roots in behind it.
        assert_eq!(decide_ca_source(0, true, false), CaSource::Refuse);
        assert_eq!(decide_ca_source(0, false, true), CaSource::Refuse);
        assert_eq!(decide_ca_source(0, true, true), CaSource::Refuse);
        assert_eq!(decide_ca_source(1, false, false), CaSource::System);
        assert_eq!(decide_ca_source(140, true, false), CaSource::System);
        assert_eq!(decide_ca_source(3, false, true), CaSource::System);
    }

    #[test]
    fn empty_string_rows_match_the_loader() {
        // SSL_CERT_FILE="" is SET to the loader (lib.rs:200): refuse, as today.
        let (f, d) = ca_paths_from(Some(OsString::from("")), None);
        assert_eq!(
            decide_ca_source(0, f.is_some(), !d.is_empty()),
            CaSource::Refuse
        );
        // SSL_CERT_DIR="" is UNSET to the loader (lib.rs:205-208, 121): the
        // system store is read, and finding nothing there gets the fallback.
        let (f, d) = ca_paths_from(None, Some(OsString::from("")));
        assert_eq!(
            decide_ca_source(0, f.is_some(), !d.is_empty()),
            CaSource::BuiltIn
        );
    }

    #[test]
    fn pem_lines_are_64_columns_and_framed() {
        let der: Vec<u8> = (0u8..=200).collect();
        let pem = pem_bundle(&[der.clone(), der]);
        assert_eq!(pem.matches("-----BEGIN CERTIFICATE-----\n").count(), 2);
        assert_eq!(pem.matches("-----END CERTIFICATE-----\n").count(), 2);
        let body: Vec<&str> = pem.lines().filter(|l| !l.starts_with("-----")).collect();
        assert!(body.iter().all(|l| l.len() <= 64), "{pem}");
        // 201 bytes -> 268 base64 chars -> 64,64,64,64,12 per certificate.
        assert_eq!(body.len(), 10);
        assert_eq!(body[4].len(), 12);
    }

    /// Positive control in the style of pnpm/pnpm#13593: the PEM we hand to
    /// yoagent is read back by the verifier's own loader, every root of it.
    /// (The file is this test's, only so the loader can read it; yoyo itself
    /// writes no file since Day 294.)
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    #[test]
    fn builtin_pem_round_trips_through_the_verifiers_loader() {
        let tmp = tempfile::tempdir().unwrap();
        let pem = builtin_roots_pem();
        let path = tmp.path().join("roots.pem");
        std::fs::write(&path, &pem).unwrap();
        let loaded = rustls_native_certs::load_certs_from_paths(Some(&path), None).certs;
        let n = loaded.len();
        assert_eq!(n, webpki_root_certs::TLS_SERVER_ROOT_CERTS.len());
        assert!(n > 100, "only {n} roots");
        // The loader counts any base64 block, parsable or not (see "Known gap"
        // above), so the count alone would pass a corrupted encoding: compare
        // every certificate byte for byte (as sets: the loader reorders).
        let mut got: Vec<&[u8]> = loaded.iter().map(|c| c.as_ref()).collect();
        let mut want: Vec<&[u8]> = webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .map(|c| c.as_ref())
            .collect();
        got.sort_unstable();
        want.sort_unstable();
        assert!(got == want, "a root changed on the way through the PEM");
    }

    /// #1323 (Day 294): the fallback hands the whole built-in PEM to yoagent
    /// once, keeps a parsed copy of every root for yoyo's own clients, and
    /// sets no environment variable (the stub stands in for yoagent here; the
    /// real call runs in a child process below).
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    #[test]
    fn builtin_fallback_goes_to_yoagent_not_to_ssl_cert_file() {
        let before = std::env::var_os(ENV_CERT_FILE);
        let pem = builtin_roots_pem();
        let mut handed: Vec<Vec<u8>> = Vec::new();
        let (note, roots) = take_builtin_roots(&pem, |p| {
            handed.push(p.to_vec());
            Ok(7)
        })
        .expect("the stub accepts");
        assert_eq!(handed, vec![pem.as_bytes().to_vec()]);
        assert_eq!(roots.len(), webpki_root_certs::TLS_SERVER_ROOT_CERTS.len());
        assert_eq!(
            note,
            "note: no CA certificates found on this system; using yoyo's built-in \
             Mozilla roots (set SSL_CERT_FILE to use your own)"
        );
        assert_eq!(std::env::var_os(ENV_CERT_FILE), before);
    }

    #[test]
    fn yoagent_refusing_the_roots_is_the_no_roots_error() {
        let err = take_builtin_roots(
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
            |_| Err("a certificate cannot be used as a root (\u{1b}[31mbad)".to_string()),
        )
        .unwrap_err();
        assert!(
            err.starts_with(
                "error: no CA certificates could be loaded, so yoyo cannot open any HTTPS"
            ),
            "{err}"
        );
        assert!(
            err.contains(
                "No system CA store was found, and yoyo's built-in roots could not be \
                 loaded (a certificate cannot be used as a root (\\x1b[31mbad))."
            ),
            "{err}"
        );
        assert!(!err.as_bytes().contains(&0x1b), "{err:?}");
    }

    /// The certificates reach the builder: a garbage root makes the client
    /// fail to build (rustls parses roots at build time), so `Err` here proves
    /// [`with_roots`] applied them, and `None` / the real roots build fine.
    #[test]
    fn with_roots_applies_the_roots_only_when_given() {
        let garbage = reqwest::Certificate::from_der(b"not a certificate").unwrap();
        let build = |roots: Option<&[reqwest::Certificate]>| {
            with_roots(reqwest::Client::builder(), roots).build()
        };
        assert!(build(Some(std::slice::from_ref(&garbage))).is_err());
        assert!(build(None).is_ok());
        assert!(build(Some(&[])).is_ok());
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        {
            let real =
                reqwest::Certificate::from_pem_bundle(builtin_roots_pem().as_bytes()).unwrap();
            assert!(build(Some(&real)).is_ok());
        }
        // The production seam reads the process-wide copy, which only the
        // startup step sets (never this test binary), so it changes nothing.
        assert!(FALLBACK_ROOTS.get().is_none());
        assert!(add_fallback_roots(reqwest::Client::builder())
            .build()
            .is_ok());
    }

    const REAL_YOAGENT_CHILD_ENV: &str = "YOYO_TLS_REAL_YOAGENT_CHILD";

    /// The real `yoagent::tls::add_root_certificates` accepts the built-in PEM
    /// (no non-CERTIFICATE block, every root usable). Run in a re-exec'd child,
    /// because the call is process-wide and would change every later client in
    /// this test binary; the child's environment has no `SSL_CERT_FILE`, and
    /// it checks the fallback leaves it unset.
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    #[test]
    fn real_yoagent_accepts_the_builtin_roots() {
        if std::env::var_os(REAL_YOAGENT_CHILD_ENV).is_some() {
            let (_, roots) = take_builtin_roots(&builtin_roots_pem(), |p| {
                yoagent::tls::add_root_certificates(p).map_err(|e| e.to_string())
            })
            .expect("yoagent refused the built-in roots");
            assert!(std::env::var_os(ENV_CERT_FILE).is_none());
            println!("ROOTS\t{}", roots.len());
            return;
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "tls_preflight::tests::real_yoagent_accepts_the_builtin_roots",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(REAL_YOAGENT_CHILD_ENV, "1")
            .env_remove(ENV_CERT_FILE)
            .env_remove(ENV_CERT_DIR)
            .output()
            .expect("re-run the test binary as the child");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "child failed:\n{stdout}");
        // libtest prints the row after "test <name> ... " on the same line.
        let got = stdout
            .split("ROOTS\t")
            .nth(1)
            .and_then(|r| r.split_whitespace().next());
        let want = webpki_root_certs::TLS_SERVER_ROOT_CERTS.len().to_string();
        assert_eq!(got, Some(want.as_str()), "{stdout}");
    }

    fn fixed(p: PathProblem) -> impl Fn(&Path) -> PathProblem {
        move |_| p.clone()
    }

    fn never(_: &Path) -> PathProblem {
        panic!("a path was described although the env must not be refused")
    }

    #[test]
    fn empty_file_renders_the_full_message() {
        // Probe (Day 249): SSL_CERT_FILE=<empty file> -> reqwest Client::new() panic.
        let f = PathBuf::from("/tmp/corp-ca.pem");
        let got = ca_env_problem(Some(&f), &[], 0, fixed(PathProblem::Empty), never);
        assert_eq!(
            got.as_deref(),
            Some(
                "error: no CA certificates could be loaded, so yoyo cannot open any HTTPS \
                 connection (including to the model provider).\n  \
                 SSL_CERT_FILE is \"/tmp/corp-ca.pem\", which is empty.\n\
                 Point SSL_CERT_FILE at a PEM CA bundle, or unset it."
            )
        );
    }

    #[test]
    fn refuses_each_measured_panic_shape_naming_variable_and_problem() {
        let f = PathBuf::from("/x/ca.pem");
        // (problem, expected fragment) -- each row is a shape probed to panic.
        let file_rows = [
            (
                PathProblem::Missing,
                "SSL_CERT_FILE is \"/x/ca.pem\", which does not exist.",
            ),
            (
                PathProblem::Empty,
                "SSL_CERT_FILE is \"/x/ca.pem\", which is empty.",
            ),
            (
                PathProblem::NoPem,
                "SSL_CERT_FILE is \"/x/ca.pem\", which contains no PEM certificates.",
            ),
            (
                PathProblem::WrongKind("is a directory, not a file"),
                "SSL_CERT_FILE is \"/x/ca.pem\", which is a directory, not a file.",
            ),
            (
                PathProblem::Blank,
                "SSL_CERT_FILE is set to an empty value.",
            ),
        ];
        for (problem, want) in file_rows {
            let msg = ca_env_problem(Some(&f), &[], 0, fixed(problem.clone()), never)
                .unwrap_or_else(|| panic!("{problem:?} must be refused"));
            assert!(msg.contains(want), "{problem:?}: {msg}");
            assert!(msg.ends_with("Point SSL_CERT_FILE at a PEM CA bundle, or unset it."));
        }
        let d = vec![PathBuf::from("/x/certs")];
        let dir_rows = [
            (
                PathProblem::Missing,
                "SSL_CERT_DIR is \"/x/certs\", which does not exist.",
            ),
            (
                PathProblem::Empty,
                "SSL_CERT_DIR is \"/x/certs\", which is empty.",
            ),
            (
                PathProblem::NoPem,
                "SSL_CERT_DIR is \"/x/certs\", which contains no PEM certificates.",
            ),
        ];
        for (problem, want) in dir_rows {
            let msg = ca_env_problem(None, &d, 0, never, fixed(problem.clone()))
                .unwrap_or_else(|| panic!("{problem:?} must be refused"));
            assert!(msg.contains(want), "{problem:?}: {msg}");
            assert!(msg.ends_with(
                "Point SSL_CERT_DIR at a directory of PEM CA certificates, or unset it."
            ));
        }
    }

    #[test]
    fn both_variables_bad_names_both_and_says_unset_both() {
        let f = PathBuf::from("/x/ca.pem");
        let d = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        let msg = ca_env_problem(
            Some(&f),
            &d,
            0,
            fixed(PathProblem::Missing),
            fixed(PathProblem::Empty),
        )
        .unwrap();
        assert!(msg.contains("SSL_CERT_FILE is \"/x/ca.pem\", which does not exist."));
        assert!(msg.contains("SSL_CERT_DIR entry \"/a\", which is empty."));
        assert!(msg.contains("SSL_CERT_DIR entry \"/b\", which is empty."));
        assert!(msg.ends_with("or unset both."));
    }

    #[test]
    fn never_refuses_when_unset_or_when_any_certificate_loaded() {
        // Unset/unset: the loader reads the system store; not judged here.
        assert_eq!(ca_env_problem(None, &[], 0, never, never), None);
        // Probed to WORK (Day 249): valid bundle; bundle+garbage either order;
        // bad file + valid dir; valid file + missing dir; missing:valid dir list.
        // All of those load >0 certificates, and that is the only thing that
        // decides -- the path descriptions are never consulted.
        let f = PathBuf::from("/bad");
        let d = vec![PathBuf::from("/missing"), PathBuf::from("/etc/ssl/certs")];
        assert_eq!(ca_env_problem(Some(&f), &[], 1, never, never), None);
        assert_eq!(ca_env_problem(None, &d, 140, never, never), None);
        assert_eq!(ca_env_problem(Some(&f), &d, 3, never, never), None);
    }

    #[test]
    fn hostile_path_bytes_are_escaped() {
        let f = PathBuf::from("/x/\u{1b}[31mca.pem");
        let msg = ca_env_problem(Some(&f), &[], 0, fixed(PathProblem::Missing), never).unwrap();
        assert!(
            f.to_string_lossy().contains('\u{1b}'),
            "fixture must be hostile"
        );
        assert!(!msg.as_bytes().contains(&0x1b), "{msg:?}");
        assert!(msg.contains("\\x1b[31mca.pem"));
    }

    #[test]
    fn env_parsing_mirrors_rustls_native_certs() {
        // SSL_CERT_FILE="" counts as set (probed: it panics).
        let (f, d) = ca_paths_from(Some(OsString::from("")), None);
        assert_eq!(f, Some(PathBuf::new()));
        assert!(d.is_empty());
        // SSL_CERT_DIR="" is the same as unset (probed: it works).
        let (f, d) = ca_paths_from(None, Some(OsString::from("")));
        assert_eq!(f, None);
        assert!(d.is_empty());
        let (_, d) = ca_paths_from(None, Some(OsString::from("/a::/b")));
        assert_eq!(d, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }

    #[test]
    fn fs_problems_describe_real_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let empty = tmp.path().join("empty.pem");
        std::fs::write(&empty, b"").unwrap();
        let text = tmp.path().join("text.pem");
        std::fs::write(&text, b"hello garbage\n").unwrap();
        let emptydir = tmp.path().join("emptydir");
        std::fs::create_dir(&emptydir).unwrap();
        let missing = tmp.path().join("nope");

        assert_eq!(fs_file_problem(Path::new("")), PathProblem::Blank);
        assert_eq!(fs_file_problem(&missing), PathProblem::Missing);
        assert_eq!(fs_file_problem(&empty), PathProblem::Empty);
        assert_eq!(fs_file_problem(&text), PathProblem::NoPem);
        assert_eq!(
            fs_file_problem(&emptydir),
            PathProblem::WrongKind("is a directory, not a file")
        );
        assert_eq!(fs_dir_problem(&missing), PathProblem::Missing);
        assert_eq!(fs_dir_problem(&emptydir), PathProblem::Empty);
        assert_eq!(fs_dir_problem(tmp.path()), PathProblem::NoPem);
        assert_eq!(
            fs_dir_problem(&text),
            PathProblem::WrongKind("is not a directory")
        );
    }

    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    #[test]
    fn loader_count_is_zero_for_panic_shapes_and_positive_for_a_bundle() {
        let tmp = tempfile::tempdir().unwrap();
        let empty = tmp.path().join("empty.pem");
        std::fs::write(&empty, b"").unwrap();
        let text = tmp.path().join("text.pem");
        std::fs::write(&text, b"hello garbage\n").unwrap();
        let missing = tmp.path().join("nope");
        assert_eq!(loaded_cert_count(Some(&empty), &[]), 0);
        assert_eq!(loaded_cert_count(Some(&text), &[]), 0);
        assert_eq!(loaded_cert_count(Some(&missing), &[]), 0);
        assert_eq!(loaded_cert_count(None, std::slice::from_ref(&missing)), 0);

        let bundle = Path::new("/etc/ssl/certs/ca-certificates.crt");
        if !bundle.is_file() {
            eprintln!(
                "skip positive half: no system bundle at {}",
                bundle.display()
            );
            return;
        }
        // Garbage appended after a real bundle still loads (probed to work).
        let mixed = tmp.path().join("mixed.pem");
        let mut bytes = std::fs::read(bundle).unwrap();
        bytes.extend_from_slice(b"\nhello garbage\n");
        std::fs::write(&mixed, bytes).unwrap();
        assert!(loaded_cert_count(Some(bundle), &[]) > 0);
        assert!(loaded_cert_count(Some(&mixed), &[]) > 0);
        assert!(loaded_cert_count(Some(&missing), &[bundle.parent().unwrap().into()]) > 0);
    }
}
