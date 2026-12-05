import * as glue from "../../../static/wasm/sosie_web.js";
import { serve, workerPort } from "./job.ts";
import type { Sosie } from "./load.ts";

const sosie = glue satisfies Sosie;

serve(workerPort(), {
  glue: () => Promise.resolve(sosie),
  wasm: (job) => {
    if (!job.draw) throw new Error("the demo worker runs draw jobs only");
    return job.draw.assets.wasm.url;
  },
});
