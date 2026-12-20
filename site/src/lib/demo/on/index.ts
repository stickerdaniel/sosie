import type { Variant } from "../seam.ts";
import Account from "./account.svelte";
import Hero from "./hero.svelte";
import Status from "./status.svelte";

export { Account, Hero, Status };

export { init } from "./init.ts";

export const enabled: Variant["enabled"] = true;
