# Changelog

All notable changes to `tpt-matrix-metal` are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The project is pre-1.0 and
not yet published; the workspace changelog is [../../CHANGELOG.md](../../CHANGELOG.md).

## [Unreleased]

### Added

- Scaffold for the Metal backend (macOS only). Hand-written Objective-C runtime bindings
  (`objc_msgSend` casts, selectors, retain and release) and the system default `MTLDevice`.
- Not yet run on macOS hardware.
