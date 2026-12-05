export const WHEN_TO_USE = `## When to use sosie

Use sosie when an agent needs to see a GitHub comment, review comment, whole review or Markdown body the way github.com shows it, as an image, without a browser.

- Check a draft before posting: write the comment as a spec ([example](examples/comment/spec.json)), then run \`sosie resolve spec.json - | sosie render - draft\` and look at \`draft-light.webp\` and \`draft-dark.webp\`.
- Show a posted comment or review elsewhere: run \`sosie resolve <GitHub link> - | sosie render - out --format png\` and attach the PNG to Slack, an email or a social post.
- Show before and after numbers: run \`sosie chart metrics.json chart\` ([example](examples/chart/metrics.json)).

sosie creates nothing on GitHub; it only reads. \`resolve\` needs network access to \`api.github.com\` and sends \`GH_TOKEN\` or \`GITHUB_TOKEN\` there only. \`render\` and \`chart\` run offline. Exit status 3 means \`render\` simplified content, and stderr names each loss.

`;
