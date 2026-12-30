import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  build: {
    // Keep every asset as its own file, so the page never needs inline content.
    assetsInlineLimit: 0,
  },
  server: {
    // While developing, `npm run dev` passes API requests to the Rust server.
    proxy: { "/api": "http://127.0.0.1:8080" },
  },
});
