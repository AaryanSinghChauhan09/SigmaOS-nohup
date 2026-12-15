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
