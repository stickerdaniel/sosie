import { join, resolve } from "node:path";

export const HERE = import.meta.dirname;
export const ROOT = resolve(HERE, "../../../..");
export const PKG = resolve(process.env.SOSIE_WEB_PKG ?? join(ROOT, "target/sosie-web-pkg"));
export const SOSIE = resolve(process.env.SOSIE_BIN ?? join(ROOT, "target/release/sosie"));
export const PORT = Number(process.env.PORT ?? 4174);
