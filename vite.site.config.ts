// Builds the Tidyelp website (deployed on Vercel). The desktop app uses vite.config.ts.
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  root: "site",
  publicDir: "../public",
  plugins: [react()],
  build: { outDir: "../dist-site", emptyOutDir: true },
  server: { fs: { allow: [".."] } },
});
