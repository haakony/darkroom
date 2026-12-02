import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

const core = process.env.NR_CORE ?? "http://127.0.0.1:47100";
const token = process.env.NR_TOKEN ?? "devtoken";

export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  plugins: [react()],
  build: { outDir: "dist", emptyOutDir: true },
  server: {
    port: 5173,
    proxy: {
      "/api": { target: core, changeOrigin: true, ws: true, headers: { "x-nr-token": token } },
    },
  },
  test: { include: ["src/**/*.test.ts"] },
});
