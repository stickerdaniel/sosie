async function readCapped(message: Request | Response, max: number): Promise<Uint8Array | undefined> {
  const reader = message.body?.getReader();
  if (Number(message.headers.get("Content-Length") ?? 0) > max) {
    await reader?.cancel();
    return undefined;
  }
  const body = new Uint8Array(max);
  let size = 0;
  for (let chunk = await reader?.read(); chunk && !chunk.done; chunk = await reader?.read()) {
    if (size + chunk.value.byteLength > max) {
      await reader?.cancel();
      return undefined;
    }
    body.set(chunk.value, size);
    size += chunk.value.byteLength;
  }
  return body.subarray(0, size);
}

export async function readObject(message: Request | Response, max: number): Promise<Record<string, unknown> | undefined> {
  const bytes = await readCapped(message, max);
  if (!bytes) return undefined;
  try {
    const value: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
  } catch {
    return undefined;
  }
}
