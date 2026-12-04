import type { Handle } from "@sveltejs/kit/hooks";
import { release } from "virtual:sosie/identity";
import { homeStructuredData, jsonLdScript } from "#lib/structured-data.ts";

const HOME_JSON_LD = jsonLdScript(homeStructuredData(release));

export const handle: Handle = ({ event, resolve }) =>
  resolve(event, {
    transformPageChunk: ({ html }) => (event.route.id === "/" ? html.replace("</head>", () => `${HOME_JSON_LD}</head>`) : html),
  });
