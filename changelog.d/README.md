# Changelog fragments

A `feat`, `fix` or `perf` pull request, or a breaking one (`type!:`), outside the scopes `site`, `ci` and `deps`, adds one file here named `<PR number>.<type>.md`, where `<type>` is `feat`, `fix`, `perf` or `breaking`. It holds one line of at most 90 characters, ending in a newline, that says what changes for a user of the `sosie` CLI or library, without a PR link. At 90 characters the entry and its link fit one line of the release page.

The version bump folds every fragment into [`docs/CHANGELOG.md`](../docs/CHANGELOG.md). See [CONTRIBUTING.md](../.github/CONTRIBUTING.md#changelog-fragments) for the rules.
