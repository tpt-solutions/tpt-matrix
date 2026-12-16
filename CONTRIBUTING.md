# Contributing to tpt-matrix

Thank you for your interest. Contributions are handled through GitHub issues only.
Please do not open pull requests; they will not be reviewed or merged.

## Reporting bugs and requesting features

Open an issue and include:

- What you were doing and what you expected to happen.
- What happened instead, including any error text.
- Your OS, GPU and driver, and the backend (Vulkan, DX12 or Metal).
- A minimal reproduction if you have one.

For security problems, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## Running the checks locally

`cargo xtask check` runs the same gate as CI: format, clippy with warnings as errors, the
workspace tests, the facade feature builds for your OS, the CI guard scripts, and
`cargo deny` when it is installed. It stops at the first failing step and names it.

## Suggested code

If you attach code or a patch to an issue, you agree to license it under the
project's dual license, MIT OR Apache-2.0, without additional terms. You confirm
that you have the right to make that grant.

Any suggested code must follow the project rules:

- Dependencies must be MIT, or dual-licensed with MIT (for example
  `MIT OR Apache-2.0`), or one of BSD-2/3, ISC, Zlib, Unicode-3.0.
- No build scripts (`build.rs`) and no `bindgen`.
- Every source file starts with `// SPDX-License-Identifier: MIT OR Apache-2.0`.
- Every `unsafe` block carries a `// SAFETY:` comment stating the invariant it relies on.
- Errors are returned, not logged. See [docs/decisions.md](docs/decisions.md).
