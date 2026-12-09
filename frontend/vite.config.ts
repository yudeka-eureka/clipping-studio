// @lovable.dev/vite-tanstack-config already includes the following — do NOT add them manually
// or the app will break with duplicate plugins:
//   - TanStack devtools (dev-only, first), tanstackStart, viteReact, tailwindcss, tsConfigPaths,
//     nitro (build-only using cloudflare as a default target), VITE_* env injection, @ path alias,
//     React/TanStack dedupe, error logger plugins, and sandbox detection (port/host/strictPort).
// Never set ssr.external or resolve.external: the Worker has no runtime module resolution, so
// the build fails. Never add compression (compressPublicAssets, vite-plugin-compression):
// hosting already compresses at the edge.
// You can pass additional config via defineConfig({ vite: { ... }, etc... }) if needed.
import { defineConfig } from "@lovable.dev/vite-tanstack-config";

// Tauri desktop target: a static SPA (no SSR server, no Nitro) written to dist/client.
// The Tauri CLI sets TAURI_ENV_PLATFORM for its before-dev/before-build commands, which keeps the
// switch cross-platform; `VITE_TARGET=tauri` forces it manually. The web build is unchanged otherwise.
const isTauriBuild =
  process.env["VITE_TARGET"] === "tauri" || Boolean(process.env["TAURI_ENV_PLATFORM"]);

export default defineConfig({
  ...(isTauriBuild ? { nitro: false as const } : {}),
  tanstackStart: {
    // Redirect TanStack Start's bundled server entry to src/server.ts (our SSR error wrapper).
    // nitro/vite builds from this
    server: { entry: "server" },
    ...(isTauriBuild
      ? { spa: { enabled: true, prerender: { outputPath: "/index.html", crawlLinks: false } } }
      : {}),
  },
  vite: {
    ...(isTauriBuild ? { clearScreen: false, envPrefix: ["VITE_", "TAURI_ENV_"] } : {}),
    server: {
      // Tauri's devUrl points at 1420 so desktop dev never collides with the web dev server (8080).
      ...(isTauriBuild ? { port: 1420, strictPort: true } : {}),
      proxy: {
        "/api": {
          target: "http://127.0.0.1:8765",
          changeOrigin: true,
        },
        "/media": {
          target: "http://127.0.0.1:8765",
          changeOrigin: true,
        },
        "/branding": {
          target: "http://127.0.0.1:8765",
          changeOrigin: true,
        },
        "/ws": {
          target: "ws://127.0.0.1:8765",
          ws: true,
        },
      },
    },
  },
});
