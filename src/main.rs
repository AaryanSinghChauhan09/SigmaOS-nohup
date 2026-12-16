//! SigmaOS nohup — faithful port of GNU coreutils nohup(1).
//!
//! Clean-room reimplementation of nohup.c observable behaviour:
//!   - parse_gnu_standard_options_only: --help/--version long options
//!     with unique-prefix abbreviation, "--" terminator, no permutation
//!     (scanning stops at the first non-option operand).
//!   - exit_internal_failure = 125, or 127 under POSIXLY_CORRECT.
//!   - stdin tty -> /dev/null opened write-only (reads fail).
//!   - stdout tty -> append to nohup.out (mode 0600), else $HOME/nohup.out;
//!     failure diagnostics + exit_internal_failure.
//!   - stderr tty -> dup2'd onto the same output file, or onto stdout
//!     when stdout is not a tty.
//!   - execvp semantics: ENOENT -> 127, other -> 126, with the
//!     "failed to run command" diagnostic on the original stderr.
//!
//! Limitations under `#![forbid(unsafe_code)]`:
//!   - No sigaction: the child does not inherit a SIGHUP SIG_IGN
//!     disposition, so it is not literally immune to hangups.
//!   - The command is spawned and waited on rather than exec'd, so a
//!     signal-killed command exits 128+sig instead of dying by signal.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{exit, Command, Stdio};

const PROGRAM_NAME: &str = "nohup";

fn prog() -> Vec<u8> {
    // nohup.c's set_program_name keeps argv[0] verbatim (unlike most
    // coreutils which strip the directory).
    env::args_os()
        .next()
        .map(|a| a.as_bytes().to_vec())
        .unwrap_or_else(|| PROGRAM_NAME.as_bytes().to_vec())
}

fn diag(msg: &[u8]) {
    let mut e = io::stderr().lock();
    let _ = e.write_all(&prog());
    let _ = e.write_all(b": ");
    let _ = e.write_all(msg);
    let _ = e.write_all(b"\n");
}

fn try_help() -> Vec<u8> {
    let mut m = b"Try '".to_vec();
    m.extend_from_slice(&prog());
    m.extend_from_slice(b" --help' for more information.\n");
    m
}

fn opt_fail(msg: &[u8]) -> ! {
    diag(msg);
    let mut e = io::stderr().lock();
    let _ = e.write_all(&try_help());
    exit(125);
}

const HELP: &str = r#"Usage: PROG COMMAND [ARG]...
  or:  PROG OPTION
Run COMMAND, ignoring hangup signals.

      --help        display this help and exit
      --version     output version information and exit

If standard input is a terminal, redirect it from an unreadable file.
If standard output is a terminal, append output to 'nohup.out' if possible,
'$HOME/nohup.out' otherwise.
If standard error is a terminal, redirect it to standard output.
To save output to FILE, use 'PROG COMMAND > FILE'.

NOTE: your shell may have its own version of nohup, which usually supersedes
the version described here.  Please refer to your shell's documentation
for details about the options it supports.

Exit status:
  125  if the nohup command itself fails
  126  if COMMAND is found but cannot be invoked
  127  if COMMAND cannot be found
  -    the exit status of COMMAND otherwise

GNU coreutils online help: <https://www.gnu.org/software/coreutils/>
Full documentation <https://www.gnu.org/software/coreutils/nohup>
or available locally via: info '(coreutils) nohup invocation'
"#;

const VERSION: &str = "nohup (GNU coreutils) 9.4\n\
Copyright (C) 2023 Free Software Foundation, Inc.\n\
License GPLv3+: GNU GPL version 3 or later <https://gnu.org/licenses/gpl.html>.\n\
This is free software: you are free to change and redistribute it.\n\
There is NO WARRANTY, to the extent permitted by law.\n\
\n\
Written by Jim Meyering.\n";

fn help_text() -> String {
    with_translation_note_string(HELP.replace("PROG", &String::from_utf8_lossy(&prog())))
}

fn lc_messages_is_en() -> bool {
    use std::sync::OnceLock;
    static EN: OnceLock<bool> = OnceLock::new();
    *EN.get_or_init(|| {
        let Ok(out) = std::process::Command::new("locale")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        let s = String::from_utf8_lossy(&out.stdout);
        s.lines().any(|l| {
            l.strip_prefix("LC_MESSAGES=")
                .map(|v| v.trim().trim_matches('"').starts_with("en_"))
                .unwrap_or(false)
        })
    })
}

/// emit_ancillary_info translation-bugs note placement.
fn with_translation_note_string(mut s: String) -> String {
    if !lc_messages_is_en() {
        if let Some(i) = s.find("\nFull documentation") {
            let tail = s.split_off(i + 1);
            s.push_str("Report any translation bugs to <https://translationproject.org/team/>\n");
            s.push_str(&tail);
        }
    }
    s
}

/// parse_gnu_standard_options_only(): scan argv left-to-right; stop at
/// the first non-option operand or "--". Long options accept unique
/// prefixes. Returns the index of the first operand.
fn parse_standard_options(args: &[OsString]) -> usize {
    // Only args[0] can be an option: every recognised option exits
    // immediately, and scanning stops at the first operand anyway.
    let Some(arg0) = args.first() else { return 0 };
    let a = arg0.as_bytes();
    if a.len() < 2 || a[0] != b'-' {
        return 0; // non-option operand ("-" alone is an operand too)
    }
    if a == b"--" {
        return 1;
    }
    if a[1] != b'-' {
        // short option: optstring is empty, first char always fails
        let c = a[1] as char;
        opt_fail(format!("invalid option -- '{c}'").as_bytes());
    }
    // long option
    let body = &a[2..];
    let (name, has_eq) = match body.iter().position(|&c| c == b'=') {
        Some(p) => (&body[..p], true),
        None => (body, false),
    };
    let matches: Vec<&str> = ["help", "version"]
        .iter()
        .copied()
        .filter(|l| l.as_bytes().starts_with(name))
        .collect();
    if matches.is_empty() {
        let mut m = b"unrecognized option '--".to_vec();
        m.extend_from_slice(body);
        m.push(b'\'');
        opt_fail(&m);
    }
    if matches.len() > 1 {
        let mut m = b"option '--".to_vec();
        m.extend_from_slice(body);
        m.extend_from_slice(b"' is ambiguous");
        for mm in &matches {
            m.extend_from_slice(b"; possibilities: '--");
            m.extend_from_slice(mm.as_bytes());
            m.push(b'\'');
        }
        opt_fail(&m);
    }
    let lname = matches[0];
    if has_eq {
        let mut m = b"option '--".to_vec();
        m.extend_from_slice(lname.as_bytes());
        m.extend_from_slice(b"' doesn't allow an argument");
        opt_fail(&m);
    }
    if lname == "help" {
        print!("{}", help_text());
    } else {
        print!("{}", VERSION);
    }
    exit(0)
}

/// GNU: isatty(1)==0 && errno==EBADF. /proc/self/fd/1 vanishes when
/// fd 1 is closed; other non-tty fds keep the symlink.
fn stdout_is_closed() -> bool {
    !io::stdout().is_terminal() && std::fs::metadata("/proc/self/fd/1").is_err()
}

fn errno_text(e: &io::Error) -> Vec<u8> {
    let s = e.to_string();
    match s.rfind(" (os error") {
        Some(i) => s.as_bytes()[..i].to_vec(),
        None => s.into_bytes(),
    }
}

/// quotef/quoteaf-style quoting for diagnostics.
fn quoteaf(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + 2);
    out.push(b'\'');
    for &c in name {
        match c {
            b'\'' => out.extend_from_slice(b"'\\''"),
            _ => out.push(c),
        }
    }
    out.push(b'\'');
    out
}

/// Open nohup.out (cwd) then $HOME/nohup.out, mode 0600 append —
/// mirroring fd_reopen/open + the umask(~0600) dance in nohup.c.
/// Never returns on total failure: prints diagnostics and exits.
fn open_nohup_out(exit_failure: i32) -> (File, PathBuf) {
    let try_open = |p: &PathBuf| -> io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(p)
    };
    let local = PathBuf::from("nohup.out");
    match try_open(&local) {
        Ok(f) => (f, local),
        Err(e1) => {
            let mut reported_home = false;
            if let Ok(home) = env::var("HOME") {
                if !home.is_empty() {
                    let hp = PathBuf::from(home).join("nohup.out");
                    match try_open(&hp) {
                        Ok(f) => return (f, hp),
                        Err(e2) => {
                            reported_home = true;
                            let mut m = b"failed to open ".to_vec();
                            m.extend_from_slice(&quoteaf(b"nohup.out"));
                            m.extend_from_slice(b": ");
                            m.extend_from_slice(&errno_text(&e1));
                            diag(&m);
                            let mut m2 = b"failed to open ".to_vec();
                            m2.extend_from_slice(&quoteaf(hp.to_string_lossy().as_bytes()));
                            m2.extend_from_slice(b": ");
                            m2.extend_from_slice(&errno_text(&e2));
                            diag(&m2);
                        }
                    }
                }
            }
            if !reported_home {
                let mut m = b"failed to open ".to_vec();
                m.extend_from_slice(&quoteaf(b"nohup.out"));
                m.extend_from_slice(b": ");
                m.extend_from_slice(&errno_text(&e1));
                diag(&m);
            }
            exit(exit_failure);
        }
    }
}

/// Reopen our own fd 1 as a File so the child can share the same open
/// file description for stdout+stderr (the safe-API stand-in for
/// dup2(1, 2)). Returns None for fd types /proc can't reopen (sockets).
fn reopen_stdout() -> Option<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/proc/self/fd/1")
        .ok()
}

fn main() {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let optind = parse_standard_options(&args);

    let exit_failure = if env::var_os("POSIXLY_CORRECT").is_some() {
        127
    } else {
        125
    };

    if optind >= args.len() {
        diag(b"missing operand");
        let mut e = io::stderr().lock();
        let _ = e.write_all(&try_help());
        exit(exit_failure);
    }

    let cmd_args = &args[optind..];
    let cmd_name = cmd_args[0].as_bytes();

    let ignoring_input = io::stdin().is_terminal();
    let redirecting_stdout = io::stdout().is_terminal();
    let stdout_closed = !redirecting_stdout && stdout_is_closed();
    let redirecting_stderr = io::stderr().is_terminal();

    // --- stdin: tty -> /dev/null opened write-only (reads fail) ---
    let stdin_cfg = if ignoring_input {
        match OpenOptions::new().write(true).open("/dev/null") {
            Ok(f) => Stdio::from(f),
            Err(e) => {
                let mut m = b"failed to render standard input unusable: ".to_vec();
                m.extend_from_slice(&errno_text(&e));
                diag(&m);
                exit(exit_failure);
            }
        }
    } else {
        Stdio::inherit()
    };

    if ignoring_input && !redirecting_stdout && !redirecting_stderr {
        diag(b"ignoring input");
    }

    // --- stdout: tty (or stderr-tty with closed stdout) -> nohup.out ---
    let mut child_stdout = Stdio::inherit();
    let mut out_file: Option<File> = None;
    if redirecting_stdout || (redirecting_stderr && stdout_closed) {
        let (f, path) = open_nohup_out(exit_failure);
        let mut m = Vec::new();
        if ignoring_input {
            m.extend_from_slice(b"ignoring input and appending output to ");
        } else {
            m.extend_from_slice(b"appending output to ");
        }
        m.extend_from_slice(&quoteaf(path.to_string_lossy().as_bytes()));
        diag(&m);
        if redirecting_stdout {
            child_stdout = Stdio::from(f.try_clone().expect("dup nohup.out"));
        }
        // stdout_closed case: fd 1 stays closed (inherit), file kept
        // only for the stderr dup below.
        out_file = Some(f);
    }

    // --- stderr: tty -> same file, or dup of stdout ---
    let mut child_stderr = Stdio::inherit();
    if redirecting_stderr {
        if !redirecting_stdout {
            let mut m = Vec::new();
            if ignoring_input {
                m.extend_from_slice(b"ignoring input and redirecting stderr to stdout");
            } else {
                m.extend_from_slice(b"redirecting stderr to stdout");
            }
            diag(&m);
        }
        if redirecting_stdout {
            // dup2(out_fd, STDERR): same file description as stdout
            child_stderr = Stdio::from(
                out_file
                    .take()
                    .expect("nohup.out")
                    .try_clone()
                    .expect("dup"),
            );
        } else if stdout_closed {
            child_stderr = Stdio::from(out_file.take().expect("nohup.out"));
        } else {
            // dup2(STDOUT_FILENO, STDERR_FILENO): stderr becomes stdout.
            // /proc/self/fd/1 reopens the same description (fails on
            // sockets — fall back to inherit).
            match reopen_stdout() {
                Some(f1) => {
                    child_stdout = Stdio::from(f1.try_clone().expect("dup fd1"));
                    child_stderr = Stdio::from(f1);
                }
                None => {
                    // Cannot reproduce dup2 on this fd type; leave
                    // stderr on the tty (documented limitation).
                }
            }
        }
    } else if let Some(f) = out_file {
        // stdout redirected, stderr not a tty: drop the spare handle.
        drop(f);
    }

    // GNU: signal(SIGHUP, SIG_IGN); execvp. We spawn + wait instead.
    let mut c = Command::new(OsString::from_vec(cmd_name.to_vec()));
    c.args(&cmd_args[1..])
        .stdin(stdin_cfg)
        .stdout(child_stdout)
        .stderr(child_stderr);

    match c.status() {
        Ok(st) => {
            if let Some(code) = st.code() {
                exit(code);
            }
            exit(128 + st.signal().unwrap_or(0));
        }
        Err(e) => {
            let eno = e.raw_os_error().unwrap_or(0);
            let status = if eno == 2 { 127 } else { 126 };
            // GNU restores the saved original stderr for this diagnostic;
            // our own stderr was never redirected, so it matches.
            let mut m = b"failed to run command ".to_vec();
            m.extend_from_slice(&quoteaf(cmd_name));
            m.extend_from_slice(b": ");
            m.extend_from_slice(&errno_text(&e));
            diag(&m);
            exit(status);
        }
    }
}
