//! Hard deny rules hold with confirmations off, in Rust as in Python
//! (`tests/test_gate_deny_survives_settings.py`). Every text the parity
//! fixture records as denied (flag 1: the deny rules; flag 2: the Windows
//! shell deny rules) is typed as a `type` and an `el_type` line; the rule
//! layer must deny it, and the confirmations-off step must keep the deny.

use std::path::PathBuf;

use serde_json::Value;
use windolive_gate::{Action, Command, Platform, Rules};

fn denied(mask: u64) -> Vec<String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gate_cases.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v["texts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t[1].as_u64().unwrap() & mask != 0)
        .map(|t| t[0].as_str().unwrap().to_string())
        .collect()
}

fn check(platform: Platform, mask: u64) {
    let texts = denied(mask);
    assert!(texts.len() > 1000, "the fixture lost its denied texts");
    let rules = Rules::new(platform);
    let mut let_through = Vec::new();
    for text in &texts {
        for verb in ["type", "el_type"] {
            let cmd = Command {
                verb: verb.into(),
                text: Some(text.clone()),
                ..Command::default()
            };
            let Some(v) = rules.rule_check(&cmd, &[]) else {
                let_through.push((verb, text.clone(), "no verdict".to_string()));
                continue;
            };
            let v = rules.without_confirmations(&cmd, v, &[]);
            if v.action != Action::Deny {
                let_through.push((verb, text.clone(), v.action.as_str().to_string()));
            }
        }
    }
    assert!(
        let_through.is_empty(),
        "{} denied texts let through, first: {:?}",
        let_through.len(),
        &let_through[..let_through.len().min(5)]
    );
}

#[test]
fn denied_texts_stay_denied_with_confirmations_off() {
    check(Platform::Linux, 1);
}

#[test]
fn windows_denied_texts_stay_denied_with_confirmations_off() {
    check(Platform::Windows, 3);
}
