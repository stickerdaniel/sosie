import { fromBase, serve, workerPort } from "./job.ts";

serve(workerPort(), fromBase("/wasm"));
