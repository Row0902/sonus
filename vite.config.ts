import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

// Two entry documents: the accessible settings window and the focus-less HUD.
// Svelte compiles the components; Tailwind 4 scans the sources it is handed.
export default defineConfig({
  plugins: [tailwindcss(), svelte()],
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
