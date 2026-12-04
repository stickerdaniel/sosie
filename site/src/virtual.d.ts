declare module "virtual:sosie/install" {
  export const blocks: ReturnType<typeof import("../plugins/repo.ts").installBlocks>;
}

declare module "virtual:sosie/licences" {
  export const licences: ReturnType<typeof import("../plugins/repo.ts").licences>;
}

declare module "virtual:sosie/primer.css";
