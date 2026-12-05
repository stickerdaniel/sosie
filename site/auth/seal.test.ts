import assert from "node:assert/strict";
import { afterEach, test } from "bun:test";
import { MARKER, SESSION } from "./cookies.ts";
import { open, rootKey, seal } from "./seal.ts";
import { CLEAR, harness, KEY, LOGGED, ROOT, sessionFor, STUBS } from "./testing.ts";

afterEach(() => {
  for (const stub of STUBS.splice(0)) assert.deepEqual(stub.unlisted, []);
  assert.deepEqual(LOGGED.splice(0), []);
});

const bytes = (value: string) => Uint8Array.from(atob(value.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
const text = (data: Uint8Array) => btoa(String.fromCharCode(...data)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

async function independentKey(): Promise<CryptoKey> {
  const material = await crypto.subtle.importKey("raw", bytes(KEY), "HKDF", false, ["deriveKey"]);
  const info = new TextEncoder().encode("sosie session aes-gcm");
  return crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(), info }, material, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
}

async function sealRaw(plain: string): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = new Uint8Array(
    await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: new TextEncoder().encode(SESSION) }, await independentKey(), new TextEncoder().encode(plain)),
  );
  return text(new Uint8Array([...iv, ...sealed]));
}

test("the session subkey is HKDF-SHA-256 of AUTH_COOKIE_KEY with the documented info and the cookie name as AAD", async () => {
  const { session } = await sessionFor();
  assert.deepEqual(await open(ROOT, await sealRaw(JSON.stringify(session))), session);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const withoutAad = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await independentKey(), new TextEncoder().encode(JSON.stringify(session)));
  assert.equal(await open(ROOT, text(new Uint8Array([...iv, ...new Uint8Array(withoutAad)]))), undefined);
});

test("AUTH_COOKIE_KEY must decode to 32 bytes", () => {
  assert.equal(rootKey(undefined), undefined);
  assert.equal(rootKey(""), undefined);
  assert.equal(rootKey(btoa("x".repeat(31))), undefined);
  assert.equal(rootKey(btoa("x".repeat(33))), undefined);
  assert.equal(rootKey("!".repeat(44)), undefined);
  assert.equal(rootKey(btoa("x".repeat(32)))?.length, 32);
  assert.equal(rootKey(text(new Uint8Array(32).fill(251)))?.length, 32);
});

test("100 sessions use 100 distinct IVs", async () => {
  const { session } = await sessionFor();
  const ivs = new Set<string>();
  for (let i = 0; i < 100; i += 1) ivs.add(text(bytes(await seal(ROOT, session)).subarray(0, 12)));
  assert.equal(ivs.size, 100);
});

test("a changed IV, ciphertext byte or tag, malformed base64 or JSON answers 401 and clears both cookies", async () => {
  const { cookie, session } = await sessionFor();
  const flip = (at: (length: number) => number) => {
    const data = bytes(cookie);
    data[at(data.length)]! ^= 1;
    return text(data);
  };
  const { access_token: _, ...incomplete } = session;
  const variants = [
    flip(() => 0),
    flip(() => 11),
    flip(() => 12),
    flip((length) => length - 17),
    flip((length) => length - 1),
    cookie.slice(0, -1),
    `${cookie}%`,
    "not*base64",
    "",
    await sealRaw("{not json"),
    await sealRaw(JSON.stringify([session])),
    await sealRaw(JSON.stringify(incomplete)),
    await sealRaw(JSON.stringify({ ...session, v: 2 })),
    await sealRaw(JSON.stringify({ ...session, sid: "short" })),
    await sealRaw(JSON.stringify({ ...session, id: 0 })),
  ];
  for (const variant of variants) {
    const h = harness();
    const sent = await h.send("/auth/session", { cookies: { [SESSION]: variant, [MARKER]: session.sid } });
    assert.equal(sent.status, 401, variant);
    assert.deepEqual(sent.body, { signedIn: false, reason: "expired" });
    assert.deepEqual(sent.cookies, [CLEAR.session, CLEAR.marker]);
    assert.equal(h.github.calls.length, 0);
  }
});

test("a cookie sealed under another AUTH_COOKIE_KEY does not open", async () => {
  const { cookie } = await sessionFor();
  assert.equal(await open(rootKey(btoa("y".repeat(32)))!, cookie), undefined);
});
