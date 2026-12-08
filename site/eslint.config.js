import tsParser from "@typescript-eslint/parser";
import svelte from "eslint-plugin-svelte";

export default [
  { ignores: [".svelte-kit/", "build/", ".pages/", ".pages-auth/", ".pages-auth-off/", "node_modules/", "test-results/", "playwright-report/"] },
  ...svelte.configs.base,
  {
    files: ["**/*.svelte"],
    languageOptions: { parserOptions: { parser: tsParser } },
    rules: { "svelte/no-at-html-tags": "error" },
  },
  {
    files: ["**/*.svelte.ts"],
    languageOptions: { parser: tsParser },
  },
];
