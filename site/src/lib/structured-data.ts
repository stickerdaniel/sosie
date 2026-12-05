import { HOME, ORIGIN } from "./home.ts";
import { OPERATOR } from "./legal.ts";

type Release = { version: string; url: string; repository: string };

const JSON_SCRIPT_ESCAPE: Record<string, string> = {
  "<": "\\u003C",
  ">": "\\u003E",
  "&": "\\u0026",
  "\u2028": "\\u2028",
  "\u2029": "\\u2029",
};

export const serializeStructuredData = (value: unknown): string =>
  JSON.stringify(value).replace(/[<>&\u2028\u2029]/g, (character) => JSON_SCRIPT_ESCAPE[character]!);

export function homeStructuredData(release: Release) {
  const root = `${ORIGIN}/`;
  return {
    "@context": "https://schema.org",
    "@graph": [
      {
        "@type": "WebSite",
        "@id": `${root}#website`,
        url: root,
        name: "sosie",
        description: HOME.description,
        inLanguage: "en",
        sameAs: [release.repository],
        about: { "@id": `${root}#software` },
        publisher: { "@id": `${root}#organization` },
      },
      {
        "@type": "SoftwareApplication",
        "@id": `${root}#software`,
        name: "sosie",
        description: HOME.description,
        url: root,
        applicationCategory: "DeveloperApplication",
        operatingSystem: "macOS, Linux, Windows",
        softwareVersion: release.version.replace(/^v/, ""),
        downloadUrl: release.url,
        license: "https://www.apache.org/licenses/LICENSE-2.0",
        isAccessibleForFree: true,
        sameAs: [release.repository],
        publisher: { "@id": `${root}#organization` },
      },
      {
        "@type": "Organization",
        "@id": `${root}#organization`,
        name: OPERATOR.name,
        url: root,
        description: `${OPERATOR.name} builds and maintains sosie.`,
        contactPoint: { "@type": "ContactPoint", contactType: "customer support", email: OPERATOR.email, url: `${root}contact` },
        address: { "@type": "PostalAddress", ...OPERATOR.address },
      },
    ],
  };
}

export const jsonLdScript = (value: unknown) => `<script type="application/ld+json">${serializeStructuredData(value)}</script>`;
