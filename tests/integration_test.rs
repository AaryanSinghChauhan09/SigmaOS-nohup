// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for sigmaos-nohup (AAA pattern).
//! Exit codes verified against GNU nohup (coreutils).

use std::process::Command;

fn nohup(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_nohup"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_and_version_exit_zero() {
    // Arrange & Act & Assert
    let help = nohup(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage:"));

    let ver = nohup(&["--version"]);
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("nohup"));
}

#[test]
fn missing_operand_exits_125() {
    // Arrange & Act & Assert — GNU nohup uses 125 for its own failures
    let out = nohup(&[]);

    // Assert
    assert_eq!(out.status.code(), Some(125));
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing operand"));
}

#[test]
fn runs_command_and_propagates_status() {
    // Arrange & Act & Assert
    assert_eq!(nohup(&["true"]).status.code(), Some(0));
    assert_eq!(nohup(&["false"]).status.code(), Some(1));
    assert_eq!(nohup(&["sh", "-c", "exit 42"]).status.code(), Some(42));
}

#[test]
fn passes_arguments_through() {
    // Arrange & Act
    let out = nohup(&["echo", "hello", "world"]);

    // Assert
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello world");
}

#[test]
fn nonexistent_command_exits_127() {
    // Arrange & Act
    let out = nohup(&["/nonexistent_cmd_xyz"]);

    // Assert — GNU nohup: 127 for command-not-found
    assert_eq!(out.status.code(), Some(127));
}

// ---- binary-level differential tests vs GNU nohup ----

use std::process::Stdio;

/// Run both binaries with argv[0]="nohup" (via `exec -a`) and compare
/// stdout+stderr+exit code byte-for-byte.
fn diff_case(args: &[&str]) -> Result<(), String> {
    let run = |prog: &str| -> (Vec<u8>, Vec<u8>, i32) {
        let c = Command::new("bash")
            .args(["-c", "exec -a nohup \"$@\"", "nohup"])
            .arg(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = c.wait_with_output().unwrap();
        (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
    };
    let g = run("/usr/bin/nohup");
    let o = run(env!("CARGO_BIN_EXE_nohup"));
    if g != o {
        return Err(format!(
            "args={args:?}\n  gnu: out={:?} err={:?} rc={}\n  our: out={:?} err={:?} rc={}",
            String::from_utf8_lossy(&g.0),
            String::from_utf8_lossy(&g.1),
            g.2,
            String::from_utf8_lossy(&o.0),
            String::from_utf8_lossy(&o.1),
            o.2
        ));
    }
    Ok(())
}

#[test]
fn differential_option_matrix() {
    let cases: &[&[&str]] = &[
        &["--help"],
        &["--version"],
        &["--he"],
        &["--vers"],
        &["--h"],
        &["--v"],
        &["--help=x"],
        &["--version="],
        &["--bogus"],
        &["-x"],
        &["-h"],
        &["--"],
        &["-"],
        &["foo", "--version"],
        &["--", "--help"],
        &["--help", "--bogus"],
        &["--bogus", "--help"],
        &["cmd", "--help"],
        &[],
        &["echo", "hello", "world"],
        &["sh", "-c", "exit 42"],
        &["true"],
        &["false"],
        &["/nonexistent_cmd_xyz"],
        &["/etc/hostname"], // exists but not executable -> 126
    ];
    let mut fails = Vec::new();
    for args in cases {
        if let Err(e) = diff_case(args) {
            fails.push(e);
        }
    }
    assert!(
        fails.is_empty(),
        "{} diffs:\n{}",
        fails.len(),
        fails.join("\n")
    );
}

#[test]
fn differential_posixly_correct() {
    // POSIXLY_CORRECT flips exit_internal_failure 125 -> 127
    let run = |prog: &str, posix: bool| -> i32 {
        let mut c = Command::new("bash");
        c.args(["-c", "exec -a nohup \"$@\"", "nohup"])
            .arg(prog)
            .env_remove("POSIXLY_CORRECT");
        if posix {
            c.env("POSIXLY_CORRECT", "1");
        }
        c.status().unwrap().code().unwrap_or(-1)
    };
    assert_eq!(
        run("/usr/bin/nohup", true),
        run(env!("CARGO_BIN_EXE_nohup"), true)
    );
    assert_eq!(
        run("/usr/bin/nohup", false),
        run(env!("CARGO_BIN_EXE_nohup"), false)
    );
}
