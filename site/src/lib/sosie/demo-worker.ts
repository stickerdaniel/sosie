import * as glue from "../../../static/wasm/sosie_web.js";
import { serve, workerPort } from "./job.ts";
import type { Sosie } from "./load.ts";

const sosie = glue satisfies Sosie;

serve(workerPort(), {
  glue: () => Promise.resolve(sosie),
  wasm: (draw) => {
    if (!draw) throw new Error("the demo worker runs draw jobs only");
    return draw.assets.wasm.url;
  },
});
