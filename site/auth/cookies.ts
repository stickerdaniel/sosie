export const SESSION = "__Secure-sosie_session";
export const MARKER = "sosie_signed_in";
export const TRY = "sosie_try";
export const OUT = "sosie_out";

const SCOPES = {
  [SESSION]: "Path=/auth/; Secure; HttpOnly; SameSite=Strict",
  [MARKER]: "Path=/; Secure; SameSite=Lax",
  [TRY]: "Path=/; Secure; SameSite=Lax",
  [OUT]: "Path=/; Secure; SameSite=Lax",
} as const;

type Name = keyof typeof SCOPES;

export const setCookie = (name: typeof SESSION | typeof MARKER, value: string, maxAge: number) =>
  `${name}=${value}; Max-Age=${maxAge}; ${SCOPES[name]}`;

export const clearCookie = (name: Name) => `${name}=; Max-Age=0; ${SCOPES[name]}`;

export class Jar {
  readonly #values = new Map<string, string[]>();

  constructor(header: string | null) {
    for (const part of (header ?? "").split(";")) {
      const at = part.indexOf("=");
      if (at < 0) continue;
      const name = part.slice(0, at).trim();
      if (name) this.#values.set(name, [...(this.#values.get(name) ?? []), part.slice(at + 1).trim()]);
    }
  }

  has(name: Name): boolean {
    return this.#values.has(name);
  }

  first(name: Name): string | undefined {
    return this.#values.get(name)?.[0];
  }

  only(name: Name): string | undefined {
    const values = new Set(this.#values.get(name));
    return values.size === 1 ? [...values][0] : undefined;
  }
}
