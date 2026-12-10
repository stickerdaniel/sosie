import type { Handle } from "@sveltejs/kit/hooks";
import { release } from "virtual:sosie/identity";
import { homeStructuredData, jsonLdScript } from "#lib/structured-data.ts";

const HOME_JSON_LD = jsonLdScript(homeStructuredData(release));

export const handle: Handle = ({ event, resolve }) => {
  const scripts: string[] = [];
  return resolve(event, {
    preload: ({ type, path }) => {
      if (type === "js") scripts.push(path);
      return type === "css";
    },
    transformPageChunk: ({ html }) => {
      const preloads = scripts.map((path) => `<link rel="modulepreload" href="${encodeURI(path)}" fetchpriority="low">`).join("");
      return html.replace("</head>", () => `${preloads}${event.route.id === "/" ? HOME_JSON_LD : ""}</head>`);
    },
  });
};
