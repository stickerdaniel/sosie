export const WHEN_TO_USE = `## When to use sosie

- Preview a draft before posting on GitHub: run \`npx skills add stickerdaniel/sosie\` and follow [SKILL.md](skills/sosie/SKILL.md). Wait for the user's explicit yes on the rendered image.
- Export a posted comment or review as PNG: run \`sosie resolve <GitHub link> - | sosie render - out --format png\`.
- Draw before-and-after metrics: run \`sosie chart metrics.json chart\` ([example](examples/chart/metrics.json)).

Run \`sosie update\` before the first \`preview\` or \`resolve\`; on failure, keep the installed binary and report stderr.

sosie posts nothing to GitHub. \`preview\` and \`resolve\` send draft Markdown to GitHub's Markdown API, so pass no private draft GitHub must not see. Both reach \`api.github.com\` and \`avatars.githubusercontent.com\` and send \`GH_TOKEN\` or \`GITHUB_TOKEN\` to \`api.github.com\` only. \`render\` and \`chart\` run offline. Exit 3 means \`render\` simplified content; stderr lists each loss.

`;
