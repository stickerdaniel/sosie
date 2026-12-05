declare module "sosie:auth-build" {
  export const sha: string;
  export const clientId: string;
  export const headers: readonly (readonly [string, string])[];
}

declare module "bun:test" {
  export function test(name: string, fn: () => void | Promise<void>, timeout?: number): void;
  export function describe(name: string, fn: () => void): void;
  export function afterEach(fn: () => void | Promise<void>): void;
}
