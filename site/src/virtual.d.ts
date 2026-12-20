declare module "virtual:sosie/install" {
  export const tabs: ReturnType<typeof import("../plugins/repo.ts").installTabs>;
  export const widest: string;
}

declare module "virtual:sosie/identity" {
  export const release: ReturnType<typeof import("../plugins/readme.ts").release>;
  export const build: string;
  export const year: number;
}

declare module "virtual:sosie/home" {
  export const hero: ReturnType<typeof import("../plugins/slots.ts").hero>;
  export const slots: import("../plugins/slots.ts").Slot[];
  export const og: ReturnType<typeof import("../plugins/slots.ts").ogImage>;
}

declare module "virtual:sosie/primer.css";

declare module "virtual:sosie/critical-font.css";

declare module "virtual:sosie/demo" {
  type Variant = import("./lib/demo/seam.ts").Variant;
  export const Hero: Variant["Hero"];
  export const Account: Variant["Account"];
  export const Status: Variant["Status"];
  export const init: Variant["init"];
  export const enabled: Variant["enabled"];
}
