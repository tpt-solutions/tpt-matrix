# Contributing to tpt-matrix

Thank you for contributing. By submitting a contribution you agree to the terms below.

## License of contributions

tpt-matrix is dual-licensed under MIT OR Apache-2.0. Unless you state otherwise,
any contribution you intentionally submit for inclusion is provided under the
same dual license, without additional terms or conditions. You confirm that
you have the right to make that grant.

## Dependency policy

- Dependencies must be MIT, or dual-licensed with MIT (for example
  `MIT OR Apache-2.0`), or one of BSD-2/3, ISC, Zlib, Unicode-3.0.
- Reject Apache-only, GPL, LGPL and AGPL crates.
- No crate may require a C compiler through `build.rs`. Do not add build scripts or `bindgen`.
- `cargo deny check` must pass.

## Before opening a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 tools/ci/check_no_build_scripts.py
```

## Conventions

- Every source file starts with `// SPDX-License-Identifier: MIT OR Apache-2.0`.
- Every `unsafe` block carries a `// SAFETY:` comment stating the invariant it relies on.
- Do not edit `crates/tpt-matrix-core/src/vulkan/sys.rs` by hand. Change the generator and regenerate.
- Public items need rustdoc.
- Errors are returned, not logged. See [docs/decisions.md](docs/decisions.md).
