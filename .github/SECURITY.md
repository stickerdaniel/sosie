# Security policy

## Reporting a vulnerability

Report a vulnerability through GitHub's private vulnerability reporting: open the [Security tab](https://github.com/stickerdaniel/sosie/security) and choose "Report a vulnerability". Do not open a public issue for it.

Include the input that triggers the problem, the commit you tested, and what happens: a crash, a hang, memory growth or wrong output.

## Scope

The core takes untrusted input. In scope:

- Input that gets past the limits in [SPEC.md](../SPEC.md#limits): a size, a pixel count or a cache budget that the core exceeds, or an allocation before the limit check.
- Input that makes the core panic or run without end.
- Input that makes the core open a file, make a network call or read the clock.

Out of scope: output that differs from GitHub without a security impact. Report such a difference with the rendering mismatch form.

## Supported versions

Reports apply to the [latest release](https://github.com/stickerdaniel/sosie/releases/latest) and to the `main` branch. A fix ships in a new release. The project site deploys from `main`, so a report about the site applies to `main`.
