# Reviews and review comments

The spec is GitHub's request body for the post plus `repo`, `pr` and `preview`. `commit_id` is the head: `gh pr view 34 --repo owner/name --json headRefOid -q .headRefOid`.

A review:

```sh
jq -n --rawfile body body.md --rawfile c1 c1.md \
  '{repo: "owner/name", pr: 34, commit_id: "<head sha>", event: "COMMENT", body: $body,
    comments: [{path: "src/lib.rs", line: 12, body: $c1}],
    preview: {login: "their-login", author_association: "MEMBER"}}' > spec.json
```

A single review comment has `path`, `line` and `body` at the top level instead of `event` and `comments`.

After the yes, post the spec without its sosie fields:

```sh
jq 'del(.repo, .pr, .preview)' spec.json | gh api --method POST repos/owner/name/pulls/34/reviews --input -
jq 'del(.repo, .pr, .preview)' spec.json | gh api --method POST repos/owner/name/pulls/34/comments --input -
```

sosie cannot draw a reply in a review thread. Show the person the exact reply text, say that no image exists, and post it only after their yes to that text.
