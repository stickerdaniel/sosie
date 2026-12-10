# Security policy

## Reporting a vulnerability

Report a vulnerability through GitHub's private vulnerability reporting: open the [Security tab](https://github.com/stickerdaniel/sosie/security) and choose "Report a vulnerability". Do not open a public issue for it.

Include the input that triggers the problem, the commit you tested, and what happens: a crash, a hang, memory growth or wrong output.

## Scope

The core takes untrusted input. In scope:

- Input that gets past the limits in [SPEC.md](../SPEC.md#limits): a size, a pixel count or a cache budget that the core exceeds, or an allocation before the limit check.
- Input that makes the core panic or run without end.
- Input that makes the core open a file, make a network call or read the clock.

The site's optional GitHub sign-in is also in scope: a GitHub token that reaches a log, a URL, Web Storage or an error message; a sign-in that another site can start or finish; and a session cookie that reaches a path outside `/auth/`.

Out of scope: output that differs from GitHub without a security impact. Report such a difference with the rendering mismatch form.

## Site sign-in

The demo on sosie.page offers a GitHub sign-in only when GitHub's hourly limit for the visitor's network address has too few requests left for the link. The sign-in asks for no scope and reads public data only.

- sosie.page keeps an encrypted session cookie that only its `/auth` endpoints receive, for up to 6 months without use.
- The page holds an 8-hour access token in memory while it is open.
- The page sends the token only to `api.github.com`: as a bearer on the API reads, `POST /markdown` and the `POST /graphql` queries for a review's reactions and its threads' resolved state. The page sends `POST /graphql` only with a token.
- During the round trip to GitHub, the tab keeps a one-time verifier in `sessionStorage`.
- A sign-out is confirmed only when the page says "Signed out". The page has then deleted this browser's encrypted session and asked GitHub to revoke the last known access token.
- While the page says "Signing out…", "Sign-out is not confirmed yet" or "Sign-out is not confirmed in this tab", that tab has no confirmation. While the pending sign-out is still stored, sosie.page tries again at the next visit.
- If no attempt succeeds before the browser drops the pending sign-out, after at most 7 days in Safari and up to 6 months elsewhere, the browser can still hold the encrypted cookie and can be signed in again at a later visit.
- A visitor who cannot get "Signed out" clears the site data for sosie.page or removes the app in GitHub's [authorized apps settings](https://github.com/settings/applications).
- Sign-out does not revoke the app's authorization and does not guarantee that GitHub invalidates the refresh token. The visitor can do both in the same settings.

## Supported versions

Reports apply to the [latest release](https://github.com/stickerdaniel/sosie/releases/latest) and to the `main` branch. A fix ships in a new release. The project site deploys from `main`, so a report about the site applies to `main`.
