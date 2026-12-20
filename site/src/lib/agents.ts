export const WHEN_TO_USE = `## When to use sosie

- Keep a human in the loop before posting to GitHub: run \`npx skills add stickerdaniel/sosie\` and follow [SKILL.md](skills/sosie/SKILL.md). Render the exact GitHub image of every draft issue, pull request, comment or review, show it to the user and post only after they explicitly approve that draft.
- Share a posted comment or review outside GitHub: run \`sosie resolve <GitHub link> - | sosie render - out --format png\` and attach the PNG to Slack, email or a social post.
- Back a pull request with before-and-after numbers: run \`sosie chart metrics.json chart\` ([example](examples/chart/metrics.json)).

Run \`sosie update\` before the first \`preview\` or \`resolve\` of a run; if it fails, keep the installed version and report its error line.

sosie posts nothing to GitHub itself. \`preview\` and \`resolve\` send draft Markdown to GitHub's Markdown API, so never preview a draft that GitHub must not see. Both need network access to \`api.github.com\` and \`avatars.githubusercontent.com\`, and send \`GH_TOKEN\` or \`GITHUB_TOKEN\` to \`api.github.com\` only. \`render\` and \`chart\` run offline. Exit status 3 means \`render\` simplified content, and stderr names each loss.

`;
