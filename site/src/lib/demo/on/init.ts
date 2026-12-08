import { startAuth } from "#lib/auth/page.ts";
import type { Variant } from "../seam.ts";

export const init: Variant["init"] = () => startAuth();
