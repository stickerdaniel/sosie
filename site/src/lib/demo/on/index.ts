import type { Variant } from "../seam.ts";
import Account from "./account.svelte";
import Hero from "./hero.svelte";

export { Account, Hero };

export { init } from "./init.ts";

export const enabled: Variant["enabled"] = true;
