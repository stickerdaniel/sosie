---
name: sosie
description: Get a person's approval on an image of each GitHub text before you post it. Use when you draft, post or edit an issue, a pull request or a comment, or draft or post a review or a review comment.
---

# sosie

A person approves every GitHub text you post for them, from sosie's image of that exact draft. If `sosie` is missing, install it from https://sosie.page.

When the repository belongs to someone else, follow [contributing.md](contributing.md) before you draft.

1. Save the draft to `body.md` and build the spec from it, so image and post share the same bytes:

   ```sh
   jq -n --rawfile body body.md \
     '{repo: "owner/name", issue: 12, body: $body, preview: {login: "their-login", author_association: "MEMBER"}}' > spec.json
   ```

   `author_association` is the person's role in that repository: `OWNER`, `MEMBER`, `COLLABORATOR`, `CONTRIBUTOR` or `NONE`. Keep titles out of the spec; omit `issue` for a new issue or pull request. When you create one or change its title, send the exact title as text with the image. For a review or a review comment, build the spec from [reviews.md](reviews.md).

2. `resolve` sends the body to GitHub's Markdown API, so resolve no draft that GitHub must not see.

   ```sh
   rm -f draft-light.webp draft-dark.webp
   sosie resolve spec.json draft.json && sosie render draft.json draft
   ```

3. Send the person `draft-light.webp` only when this command exits 0 or 3. On 3, list every loss line from stderr under the image.
4. Post only after the person explicitly says yes to the image of this draft. The yes covers the title, `body.md`, each inline comment file and each review field; any change to one, even a typo fix, needs a new render and a new yes.
5. Post the approved draft unchanged, for example with `--body-file body.md`.
