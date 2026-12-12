---
name: sosie
description: Get a person's approval on an image of each GitHub text before you post it. Use when you draft, post or edit an issue, a pull request or its description, a comment, a review or a review comment.
---

# sosie

A person approves every GitHub text you post for them, from sosie's image of that exact draft. If `sosie` is missing, install it from https://sosie.page.

When the repository belongs to someone else, follow [contributing.md](contributing.md) before you draft.

1. Save the draft to `body.md` and build the spec from it, so image and post share the same bytes:

   ```sh
   jq -n --rawfile body body.md \
     '{repo: "owner/name", issue: 12, body: $body, preview: {login: "their-login", author_association: "MEMBER"}}' > spec.json
   ```

   `author_association` is the person's role in that repository: `OWNER`, `MEMBER`, `COLLABORATOR`, `CONTRIBUTOR` or `NONE`. The spec holds the body alone: for a new issue or pull request, leave `issue` out and send the title as text with the image.

2. Run `sosie resolve spec.json - | sosie render - draft` without `--allow-fallback`.
3. Send the person the light image. On exit 3, list every loss line from stderr under it.
4. Post only after the person explicitly says yes to the image of this draft. Any change to `body.md`, even a typo fix, needs a new render and a new yes.
5. Post `body.md` unchanged, for example with `--body-file body.md`.
