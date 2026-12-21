import { defineConfig } from "vite";

export default defineConfig({
  // The shaders and the fonts are the repository's own, not copies.
  server: { fs: { allow: [".."] } },
  build: { target: "es2023" },
});
