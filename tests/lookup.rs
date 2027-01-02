//! The `lookup` command sends nothing unless it has all it needs. The request
//! itself needs an application ID and the network, and is not tested here.

use std::process::Command;

fn lookup(args: &[&str], id: &str) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_mojifolia"))
        .arg("lookup")
        .args(args)
        .env("MOJIFOLIA_NTA_ID", id)
        // No `curl` can be found, so nothing could be sent by mistake.
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(out.stdout.is_empty());
    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn nothing_is_sent_without_an_application_id_and_a_number() {
    let (code, error) = lookup(&["T7000012050002"], "");
    assert_eq!(code, Some(2));
    assert!(error.contains("nothing was sent"));
    let (code, _) = lookup(&["7000012050002"], "abc");
    assert_eq!(code, Some(2));
    let (code, _) = lookup(&[], "abc");
    assert_eq!(code, Some(2));
}

#[test]
fn the_application_id_is_not_printed() {
    let (code, error) = lookup(&["T7000012050002", "--day", "2027-01-15"], "secretid1");
    assert_eq!(code, Some(3));
    assert!(!error.contains("secretid1"));
}
