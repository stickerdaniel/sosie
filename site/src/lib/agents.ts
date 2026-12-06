export const WHEN_TO_USE = `## When to use sosie

- Get a person's OK before posting. Write the comment as a spec ([example](examples/comment/spec.json)) and run \`sosie resolve spec.json - | sosie render - draft\`. Send them the image and post only after they approve. On exit status 3, also send them the losses that stderr names.
- Show a posted comment or review elsewhere: run \`sosie resolve <GitHub link> - | sosie render - out --format png\` and attach the PNG to Slack, an email or a social post.
- Show before and after numbers: run \`sosie chart metrics.json chart\` ([example](examples/chart/metrics.json)).

sosie creates nothing on GitHub. \`resolve\` sends the draft Markdown to GitHub's Markdown API, so resolve no draft that GitHub must not see. \`resolve\` needs network access to \`api.github.com\` and \`avatars.githubusercontent.com\`, and sends \`GH_TOKEN\` or \`GITHUB_TOKEN\` to \`api.github.com\` only. \`render\` and \`chart\` run offline. Exit status 3 means \`render\` simplified content, and stderr names each loss.

`;
