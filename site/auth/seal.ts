import { SESSION } from "./cookies.ts";

export type Session = {
  access_token: string;
  access_exp: number;
  refresh_token: string;
  refresh_exp: number;
  id: number;
  login: string;
  sid: string;
  h: string;
  v: 1;
};

export const ATTEMPT = /^[0-9a-f]{32}$/;
export const HASH = /^[0-9a-f]{16}$/;
export const TOKEN = /^[\x21-\x7e]{1,255}$/;

const encoder = new TextEncoder();
const INFO = encoder.encode("sosie session aes-gcm");
const AAD = encoder.encode(SESSION);
const IV_BYTES = 12;
const keys = new Map<string, Promise<CryptoKey>>();

const base64url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

function unbase64(text: string): Uint8Array<ArrayBuffer> | undefined {
  if (!/^[A-Za-z0-9_+/-]*={0,2}$/.test(text)) return undefined;
  try {
    return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  } catch {
    return undefined;
  }
}

export function rootKey(secret: string | undefined): Uint8Array<ArrayBuffer> | undefined {
  const bytes = secret ? unbase64(secret.trim()) : undefined;
  return bytes?.length === 32 ? bytes : undefined;
}

function sessionKey(root: Uint8Array<ArrayBuffer>): Promise<CryptoKey> {
  const id = base64url(root);
  let key = keys.get(id);
  if (!key) {
    key = crypto.subtle
      .importKey("raw", root, "HKDF", false, ["deriveKey"])
      .then((material) =>
        crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(), info: INFO }, material, { name: "AES-GCM", length: 256 }, false, [
          "encrypt",
          "decrypt",
        ]),
      );
    keys.set(id, key);
  }
  return key;
}

export async function tokenHash(token: string): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(token)));
  return Array.from(digest.subarray(0, 8), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export async function seal(root: Uint8Array<ArrayBuffer>, session: Session): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(IV_BYTES));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: AAD }, await sessionKey(root), encoder.encode(JSON.stringify(session)));
  const out = new Uint8Array(IV_BYTES + sealed.byteLength);
  out.set(iv);
  out.set(new Uint8Array(sealed), IV_BYTES);
  return base64url(out);
}

const positive = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) > 0;

function isSession(value: unknown): value is Session {
  if (typeof value !== "object" || value === null) return false;
  const s = value as Record<string, unknown>;
  return (
    s.v === 1 &&
    typeof s.access_token === "string" &&
    TOKEN.test(s.access_token) &&
    typeof s.refresh_token === "string" &&
    TOKEN.test(s.refresh_token) &&
    positive(s.access_exp) &&
    positive(s.refresh_exp) &&
    positive(s.id) &&
    typeof s.login === "string" &&
    s.login.length > 0 &&
    typeof s.sid === "string" &&
    ATTEMPT.test(s.sid) &&
    typeof s.h === "string" &&
    HASH.test(s.h)
  );
}

export async function open(root: Uint8Array<ArrayBuffer>, value: string): Promise<Session | undefined> {
  const bytes = /^[A-Za-z0-9_-]+$/.test(value) ? unbase64(value) : undefined;
  if (!bytes || bytes.length <= IV_BYTES + 16) return undefined;
  try {
    const plain = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: bytes.subarray(0, IV_BYTES), additionalData: AAD },
      await sessionKey(root),
      bytes.subarray(IV_BYTES),
    );
    const session: unknown = JSON.parse(new TextDecoder().decode(plain));
    return isSession(session) ? session : undefined;
  } catch {
    return undefined;
  }
}
