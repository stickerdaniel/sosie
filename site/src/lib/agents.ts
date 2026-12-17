export const WHEN_TO_USE = `## When to use sosie

- Show the user an image preview before you post on GitHub, and post only after they approve it: run \`npx skills add stickerdaniel/sosie\` and follow the skill ([SKILL.md](skills/sosie/SKILL.md)).
- Show a posted comment or review elsewhere: run \`sosie resolve <GitHub link> - | sosie render - out --format png\` and attach the PNG to Slack, an email or a social post.
- Show before and after numbers: run \`sosie chart metrics.json chart\` ([example](examples/chart/metrics.json)).

Run \`sosie update\` before the first \`preview\` or \`resolve\` of a run; continue only when it succeeds or refuses with \`expected the standalone executable in a standard installer directory\`.

sosie creates nothing on GitHub. \`resolve\` sends the draft Markdown to GitHub's Markdown API, so resolve no draft that GitHub must not see. \`resolve\` needs network access to \`api.github.com\` and \`avatars.githubusercontent.com\`, and sends \`GH_TOKEN\` or \`GITHUB_TOKEN\` to \`api.github.com\` only. \`render\` and \`chart\` run offline. Exit status 3 means \`render\` simplified content, and stderr names each loss.

`;
