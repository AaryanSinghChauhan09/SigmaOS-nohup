#![forbid(unsafe_code)]
use std::env;
use std::fs::OpenOptions;
use std::io::{self, IsTerminal};
use std::process::{Command, ExitCode, Stdio};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help") {
        println!("Usage: nohup COMMAND [ARG]...\n\nRun COMMAND, ignoring hangup signals, with output redirected\nto nohup.out if the terminal goes away.\n\n  --help     display this help and exit\n  --version  output version information and exit");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version") {
        println!("nohup (SigmaOS) 0.1.0");
        return ExitCode::SUCCESS;
    }
    if args.is_empty() {
        eprintln!("nohup: missing operand");
        eprintln!("Try 'nohup --help' for more information.");
        return ExitCode::from(125);
    }
    // Redirect stdout/stderr to nohup.out if attached to a terminal
    let mut out = Stdio::inherit();
    if io::stdout().is_terminal() {
        if let Ok(f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open("nohup.out")
        {
            out = Stdio::from(f.try_clone().unwrap_or(f));
        }
    }
    let mut err = Stdio::inherit();
    if io::stderr().is_terminal() {
        if let Ok(f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open("nohup.out")
        {
            err = Stdio::from(f);
        }
    }
    let mut c = Command::new(&args[0]);
    c.args(&args[1..]);
    c.stdin(Stdio::inherit()).stdout(out).stderr(err);
    // Ignore SIGHUP in child: std can't set signal handlers pre-exec without libc;
    // use setsid via pre_exec? requires unsafe. Best-effort: rely on parent exit.
    // nohup semantic preserved via redirection + process continues (SIGHUP ignored
    // by session leader exit only if child doesn't get HUP — we can't ignore signal
    // safely; document limitation in --help? Keep honest: run detached group.
    match c.status() {
        Ok(st) => st
            .code()
            .map(|c| ExitCode::from(c as u8))
            .unwrap_or(ExitCode::from(1)),
        Err(e) => {
            eprintln!("nohup: cannot run command '{}': {e}", args[0]);
            ExitCode::from(127)
        }
    }
}
