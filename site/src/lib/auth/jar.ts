export const MARKER = "sosie_signed_in";
export const TRY = "sosie_try";
export const OUT = "sosie_out";

const SCOPE = "Path=/; Secure; SameSite=Lax";
const TRY_AGE = 600;
const OUT_AGE = 15_897_600;

export type Seen = { marker: string | undefined; out: boolean; attempt: string | undefined };

export interface Jar {
  read(): Seen;
  writeOut(): void;
  writeTry(attempt: string): void;
  forget(): void;
}

export function parse(header: string): Seen {
  const values = new Map<string, string>();
  for (const part of header.split(";")) {
    const at = part.indexOf("=");
    if (at < 0) continue;
    const name = part.slice(0, at).trim();
    if (!values.has(name)) values.set(name, part.slice(at + 1).trim());
  }
  return { marker: values.get(MARKER) || undefined, out: values.has(OUT), attempt: values.get(TRY) || undefined };
}

export const documentJar = (): Jar => ({
  read: () => parse(document.cookie),
  writeOut: () => void (document.cookie = `${OUT}=1; Max-Age=${OUT_AGE}; ${SCOPE}`),
  writeTry: (attempt) => void (document.cookie = `${TRY}=${attempt}; Max-Age=${TRY_AGE}; ${SCOPE}`),
  forget: () => {
    document.cookie = `${TRY}=; Max-Age=0; ${SCOPE}`;
    document.cookie = `${MARKER}=; Max-Age=0; ${SCOPE}`;
  },
});
