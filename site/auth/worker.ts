import { clientId, headers, sha } from "sosie:auth-build";
import { createAuth } from "./app.ts";

export default createAuth({ sha, clientId, headers });
