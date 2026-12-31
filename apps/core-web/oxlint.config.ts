import cloudflare from "@cloudflare/oxlint-config";
import { defineConfig } from "oxlint";

export default defineConfig({
  extends: [cloudflare],
  options: {
    typeAware: false,
    typeCheck: false,
  },
  ignorePatterns: [".next/**", "out/**", "node_modules/**", "coverage/**"],
  rules: {
    "typescript/no-explicit-any": "error",
  },
});
