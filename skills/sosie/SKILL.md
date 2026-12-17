---
name: sosie
description: Show the user an image preview of each GitHub text before you post it. Use when you draft, post or edit an issue, a pull request or a comment, or draft or post a review or a review comment.
---

# sosie

The user approves every GitHub text you post for them, from sosie's image of that exact draft.

When the repository belongs to someone else, follow [contributing.md](contributing.md) before you draft.

1. `sosie preview --help` must succeed in the environment that runs the command; otherwise install sosie with the official installer from https://sosie.page (or its package manager) and check again with the executable the installer names. No version parsing.
2. Create one private directory per draft outside the repository checkout (`mktemp -d` on Unix, or the host's scratch location) and keep `body.md`, a review's `spec.json` and its inline comment files there, so drafts never get committed and a second draft never replaces the first. Keep that directory's absolute path and the printed image paths in the conversation until the user decides; on the next turn post from that path. When the source is missing or its identity is uncertain, preview again and get a new yes.
3. Preview no draft GitHub must not see: `preview` sends it to GitHub. Keep a title out of `body.md` and send it as exact text with the image. Right before your first preview of a session, run `sosie update` with the same executable; continue only when it succeeds or refuses with `expected the standalone executable in a standard installer directory`, otherwise show its error and stop.

   ```sh
   sosie preview body.md --repo owner/name --issue 12 --login their-login --author-association MEMBER
   ```

   Pass `--author-association`, or `preview.author_association` in a review spec, only with a confirmed value; otherwise omit it.

4. Show the user the light image the last call printed, as an image (for example `![GitHub draft](<printed light path>)`), only on exit 0 or 3; on 3, list every loss line under it. Exit 1 or 2 shows nothing. Never use `--allow-fallback` for approval.
5. Post only after the user explicitly says yes to the image of this draft. The yes covers the title, `body.md`, each inline comment file and each review field. After any edit, rerun the identical command; the new image needs a new yes. Post `body.md` unchanged with `--body-file`.
6. Reviews and review comments: build the spec with jq as [reviews.md](reviews.md) shows, preview the whole spec with `sosie preview spec.json`, and after the yes post the spec without `repo`, `pr` and `preview` to the matching endpoint. Any change to head, event, body or inline fields needs a new preview and yes.
