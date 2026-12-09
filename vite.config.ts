import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";

// Two entry documents: the accessible settings window and the focus-less HUD.
export default defineConfig({
  plugins: [tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "chrome110",
    rollupOptions: {
      input: { main: "index.html", hud: "hud.html" },
    },
  },
});
