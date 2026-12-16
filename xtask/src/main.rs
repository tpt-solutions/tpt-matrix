// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Developer commands. Run with `cargo xtask <command>`.
//!
//! - `check`: the local gate. Format, clippy, the workspace tests, the feature matrix, the
//!   dependency policy (when `cargo-deny` is installed), and the CI guard scripts. It stops at
//!   the first failing step and says which one.
//! - `examples`: runs each example that works on this machine.

use std::process::{Command, ExitCode};

/// One step of the gate: a label and the program and arguments to run.
struct Step {
    label: &'static str,
    program: String,
    args: Vec<String>,
    /// When true, a missing program skips the step instead of failing the gate.
    optional: bool,
    /// When set, the step runs only on this `std::env::consts::OS`, and is skipped elsewhere.
    only_on: Option<&'static str>,
}

fn cargo(label: &'static str, args: &[&str]) -> Step {
    Step {
        label,
        program: "cargo".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        optional: false,
        only_on: None,
    }
}

/// Python is `python3` on Linux and macOS, and usually `python` on Windows.
fn python_script(label: &'static str, script: &str, extra: &[&str]) -> Step {
    // The Windows Store `python3` alias starts but exits non-zero, so check the status.
    let works = |name: &str| {
        Command::new(name)
            .arg("--version")
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    };
    let program = if works("python3") {
        "python3"
    } else {
        "python"
    };
    let mut args = vec![script.to_string()];
    args.extend(extra.iter().map(|a| a.to_string()));
    Step {
        label,
        program: program.into(),
        args,
        optional: false,
        only_on: None,
    }
}

fn gate_steps() -> Vec<Step> {
    let mut steps = vec![
        cargo("format", &["fmt", "--all", "--", "--check"]),
        cargo(
            "clippy (workspace, warnings are errors)",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
        cargo(
            "tests (workspace)",
            &["test", "--workspace", "--no-fail-fast"],
        ),
        Step {
            only_on: Some("windows"),
            ..cargo(
                "facade builds with the dx12 feature (Windows only)",
                &[
                    "check",
                    "-p",
                    "tpt-matrix",
                    "--features",
                    "dx12",
                    "--examples",
                ],
            )
        },
        Step {
            only_on: Some("macos"),
            ..cargo(
                "facade builds with the metal feature (macOS only)",
                &[
                    "check",
                    "-p",
                    "tpt-matrix",
                    "--features",
                    "metal",
                    "--examples",
                ],
            )
        },
        python_script(
            "CI guard: no build scripts or bindgen",
            "tools/ci/check_no_build_scripts.py",
            &[],
        ),
        python_script(
            "CI guard: unsafe sites have SAFETY comments",
            "tools/ci/check_safety_comments.py",
            &[],
        ),
    ];
    steps.push(Step {
        label: "dependency policy (cargo-deny)",
        program: "cargo".into(),
        args: vec!["deny".into(), "check".into()],
        optional: true,
        only_on: None,
    });
    steps
}

/// Runs one step. Returns `Ok(true)` when it ran and passed, `Ok(false)` when it was skipped.
fn run(step: &Step) -> Result<bool, String> {
    if step.only_on.is_some_and(|os| os != std::env::consts::OS) {
        println!(
            "\n==> {}\n    skipped on {}",
            step.label,
            std::env::consts::OS
        );
        return Ok(false);
    }
    println!("\n==> {}", step.label);
    let status = match Command::new(&step.program).args(&step.args).status() {
        Ok(status) => status,
        Err(e) if step.optional => {
            println!("    skipped: {} not available ({e})", step.program);
            return Ok(false);
        }
        Err(e) => return Err(format!("could not start {}: {e}", step.program)),
    };
    if status.success() {
        Ok(true)
    } else {
        Err(format!("`{} {}` failed", step.program, step.args.join(" ")))
    }
}

fn check() -> ExitCode {
    for step in gate_steps() {
        if let Err(message) = run(&step) {
            eprintln!("\ncheck failed at: {}\n{message}", step.label);
            return ExitCode::FAILURE;
        }
    }
    println!("\nall checks passed");
    ExitCode::SUCCESS
}

fn examples() -> ExitCode {
    for name in [
        "add_arrays",
        "scale_uniform",
        "particle_step",
        "image_convolution",
        "doctor",
    ] {
        let step = cargo(
            "example",
            &["run", "-q", "-p", "tpt-matrix", "--example", name],
        );
        if let Err(message) = run(&step) {
            eprintln!("\nexample {name} failed: {message}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("check") => check(),
        Some("examples") => examples(),
        _ => {
            eprintln!("usage: cargo xtask <check|examples>");
            ExitCode::FAILURE
        }
    }
}
