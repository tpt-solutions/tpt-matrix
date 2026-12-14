# Security Policy

## Supported versions

Only the latest `0.x` release receives security fixes until 1.0.

## Reporting a vulnerability

Please do not open a public issue for security problems. Report them privately
to the maintainers at TPT Solutions through the repository's private security
advisory form (GitHub: Security → Report a vulnerability). Include the affected
backend, platform, driver version, and a minimal reproduction if you have one.

We aim to acknowledge reports within 7 days.

## Scope

tpt-matrix passes shader blobs and buffer contents to GPU drivers. Memory
safety bugs in the safe API, in blob loading, or in the sub-allocator are in
scope. Bugs inside vendor drivers are out of scope, but please report them
to the vendor and let us know.
