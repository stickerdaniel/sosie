import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const field = (root: string, file: string, name: string): string => {
  const value = readFileSync(join(root, file), "utf8").match(new RegExp(`^${name} = "(.+)"$`, "m"))?.[1];
  if (!value) throw new Error(`${file}: no ${name}`);
  return value;
};

export function release(root: string) {
  const version = field(root, "Cargo.toml", "version");
  const repository = field(root, "Cargo.toml", "repository");
  return { version: `v${version}`, url: `${repository}/releases/tag/v${version}`, repository };
}

export function build(root: string): string {
  const sha = process.env.SOSIE_BUILD_SHA ?? execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
  if (!/^[0-9a-f]{40}$/.test(sha)) throw new Error(`build SHA ${sha} is no commit`);
  return sha;
}
