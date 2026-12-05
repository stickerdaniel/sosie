import { isDeepStrictEqual } from "node:util";
import { pathToFileURL } from "node:url";

export const ZONE = { name: "sosie.page", id: "a5c00e6430fc10e7302c1c0a3ab2f51a" };

const ACCEPT = 'lower(http.request.headers["accept"][*])[*]';
const PAGE = 'not http.request.uri.path contains "." and http.request.uri.path ne "/install"';

export const RULES = {
  http_request_transform: {
    ref: "sosie_markdown_mirror",
    description: "A request that asks for Markdown and not HTML gets the page's /_md mirror or the Markdown 404",
    expression: `any(${ACCEPT} contains "text/markdown") and not any(${ACCEPT} contains "text/html") and ${PAGE} and not starts_with(http.request.uri.path, "/_md/")`,
    action: "rewrite",
    action_parameters: { uri: { path: { expression: 'concat("/_md", http.request.uri.path)' } } },
    enabled: true,
  },
  http_response_headers_transform: {
    ref: "sosie_vary_accept",
    description: "Pages vary on Accept, because the Markdown rewrite depends on it",
    expression: PAGE,
    action: "rewrite",
    action_parameters: { headers: { Vary: { operation: "add", value: "Accept" } } },
    enabled: true,
  },
};

const FIELDS = ["ref", "description", "expression", "action", "action_parameters", "enabled"];
const pick = (rule) => Object.fromEntries(FIELDS.filter((field) => field in rule).map((field) => [field, rule[field]]));

export function plan(current, rule) {
  const at = current.findIndex((existing) => existing.ref === rule.ref);
  const kept = current.map((existing) => ({ id: existing.id, ...pick(existing) }));
  if (at < 0) return { before: null, rules: [...kept, rule] };
  const before = pick(current[at]);
  if (isDeepStrictEqual(before, pick(rule))) return { before, rules: null };
  kept[at] = { id: current[at].id, ...rule };
  return { before, rules: kept };
}

async function call(token, method, phase, body) {
  const response = await fetch(`https://api.cloudflare.com/client/v4/zones/${ZONE.id}/rulesets/phases/${phase}/entrypoint`, {
    method,
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: body && JSON.stringify(body),
  }).catch(() => {
    throw new Error(`${method} ${phase}: the request failed before Cloudflare answered`);
  });
  if (method === "GET" && response.status === 404) return [];
  const json = await response.json();
  if (!response.ok || !json.success) throw new Error(`${method} ${phase}: HTTP ${response.status} ${JSON.stringify(json.errors)}`);
  return json.result.rules ?? [];
}

async function main(apply) {
  const token = process.env.CLOUDFLARE_API_TOKEN;
  if (!token) throw new Error("CLOUDFLARE_API_TOKEN is not set");
  for (const [phase, rule] of Object.entries(RULES)) {
    const { before, rules } = plan(await call(token, "GET", phase), rule);
    if (!rules) {
      console.log(`${ZONE.name} ${phase}: ${rule.ref} is current`);
      continue;
    }
    console.log(`${ZONE.name} ${phase}: ${before ? "change" : "add"} ${rule.ref}`);
    if (before) console.log(`- ${JSON.stringify(before)}`);
    console.log(`+ ${JSON.stringify(rule)}`);
    if (apply) {
      await call(token, "PUT", phase, { rules });
      console.log(`${ZONE.name} ${phase}: applied`);
    }
  }
  if (!apply) console.log("Dry run. Pass --apply to write these rules.");
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  if (args.length > 1 || (args.length === 1 && args[0] !== "--apply")) {
    console.error("usage: CLOUDFLARE_API_TOKEN=... node tools/zone-rules.mjs [--apply]");
    process.exit(2);
  }
  main(args[0] === "--apply").catch((error) => {
    console.error(`zone-rules: ${error.message}`);
    process.exit(1);
  });
}
