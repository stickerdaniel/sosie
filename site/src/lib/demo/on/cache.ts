import type { View } from "#lib/sosie/job.ts";

export type CachedImage = {
  png: Blob;
  view: View;
  resolved: string;
  source: string;
  codes: string[];
};

type StoredImage = Omit<CachedImage, "png"> & { png: ArrayBuffer; savedAt: number };

const STORE = "images";
const MAX_ENTRIES = 4;
const MAX_ENTRY_BYTES = 16 * 1024 * 1024;

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("sosie-demo", 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE).createIndex("savedAt", "savedAt");
    request.onerror = () => reject(request.error);
    request.onblocked = () => {
      request.onsuccess = () => request.result.close();
      reject(new Error("The image cache is blocked"));
    };
    request.onsuccess = () => resolve(request.result);
  });
}

export async function cachedImage(link: string): Promise<CachedImage | undefined> {
  try {
    const db = await open();
    try {
      return await new Promise<CachedImage | undefined>((resolve, reject) => {
        const request = db.transaction(STORE).objectStore(STORE).get(link);
        request.onsuccess = () => {
          const image: StoredImage | undefined = request.result;
          resolve(image && { ...image, png: new Blob([image.png], { type: "image/png" }) });
        };
        request.onerror = () => reject(request.error);
      });
    } finally {
      db.close();
    }
  } catch {
    return undefined;
  }
}

export async function saveImage(link: string, image: CachedImage): Promise<void> {
  if (image.png.size + 2 * image.resolved.length > MAX_ENTRY_BYTES) return;
  try {
    const png = await image.png.arrayBuffer();
    const db = await open();
    try {
      await new Promise<void>((resolve, reject) => {
        const transaction = db.transaction(STORE, "readwrite");
        const store = transaction.objectStore(STORE);
        transaction.oncomplete = () => resolve();
        transaction.onabort = () => reject(transaction.error);
        const stored: StoredImage = { ...image, png, savedAt: performance.timeOrigin + performance.now() };
        store.put(stored, link);
        const keys = store.index("savedAt").getAllKeys();
        keys.onsuccess = () => {
          for (const key of keys.result.slice(0, -MAX_ENTRIES)) store.delete(key);
        };
      });
    } finally {
      db.close();
    }
  } catch {
    return;
  }
}
