//! Windolive's safety gate in Rust (Rust brain phase 1).
//!
//! This crate holds the parts of `windolive/safety/gate.py` that are pure
//! rules: the hard deny rules on typed text, the always-confirm key
//! combinations, and which commands get a risk check. The Python gate stays
//! the reference: `tests/parity.rs` runs every input the Python test suite
//! fed the gate (plus sweeps of key combinations and code points) and
//! requires the same verdict and reason. Regenerate the fixture with
//! `make parity-fixtures` (dev repo) after any change to the Python gate.
//!
//! Not wired in yet: no client or brain binary calls this crate, so the
//! Python gate is the only gate that decides at run time and there is no
//! path where these rules are used instead of it. The Python gate's other
//! steps are not ported: the model's risk check, the fast path and its
//! element-name floor, typed-line tracking across commands and held-key
//! order. `tests/deny_survives_settings.rs` (and
//! its Python twin) checks that a hard deny stays a deny with confirmations
//! off.

pub mod agent;
pub mod deny;
pub mod keys;
#[rustfmt::skip]
pub mod pypatterns;
pub mod rules;

/// Python's character tables and the pattern translator (shared crate).
pub use windolive_pycompat::{pattern, pyclass};

pub use deny::{deny_text, normalize_for_deny, windows_deny_text};
pub use rules::{Action, Command, Platform, Rules, Verdict};
