# AGENTS.md — SigmaOS-nohup

## Build & Test

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only; no upstream project references.
- Single `main` branch; tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.
- Fidelity target: byte-identical observable behaviour vs the reference
  tool where applicable.

## Component notes

- nohup(1)-compatible immune-to-hangup command runner: faithful port
  of GNU nohup.c — parse_gnu_standard_options_only (unique-prefix long
  opts, no permutation), nohup.out/$HOME fallback (mode 0600), tty
  stdin/stdout/stderr redirection matrix, 125/126/127 exit statuses,
  POSIXLY_CORRECT override. Documented limitation: SIGHUP SIG_IGN
  disposition requires unsafe sigaction (forbidden); child is spawned
  and waited on rather than exec'd.

## Repository Skill

- Read `.agents/skills/sigmaos-nohup-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
