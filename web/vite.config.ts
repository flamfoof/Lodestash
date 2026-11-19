import { defineConfig, type Plugin, type ProxyOptions } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const repo = resolve(__dirname, "..");
const SPRITE = resolve(repo, "docs/design/icons/icons.svg");

/**
 * One icon sprite, single-sourced from docs/design/icons/icons.svg (ADR-0012). The designer's
 * export bakes a hex stroke into every symbol; the app tints icons with `currentColor`, so the
 * served/emitted copy rewrites colour attributes. The source file is never modified.
 */
export function iconSprite(): Plugin {
  const tinted = () =>
    readFileSync(SPRITE, "utf8").replace(/\b(stroke|fill)="#[0-9a-fA-F]{3,8}"/g, '$1="currentColor"');
  return {
    name: "lodestash-icon-sprite",
    configureServer(server) {
      server.watcher.add(SPRITE);
      server.middlewares.use("/icons.svg", (_req, res) => {
        res.setHeader("content-type", "image/svg+xml");
        res.end(tinted());
      });
    },
    generateBundle() {
      this.emitFile({ type: "asset", fileName: "icons.svg", source: tinted() });
    },
  };
}

// The UI talks to the app's engine over /v1. In dev, Vite proxies to the engine the app started
// (LODESTASH_ENGINE=http://127.0.0.1:<port>; `lodestash-desktop --serve` prints the sign-in URL —
// open its path, `/session?code=…`, on this dev server instead).
//
// The proxy must speak to the engine **as the engine's own origin**. The engine answers only its
// own `Host` (else 421) and refuses any request whose `Origin` is not its own (403
// `forbidden_origin`, plan P3 Task 3.2) — and the browser's `Origin` here is this dev server's.
// So both are rewritten to the engine's; without that every write from a dev page is refused.
const engine = process.env.LODESTASH_ENGINE;

export function engineProxy(target: string): ProxyOptions {
  const origin = new URL(target).origin;
  return {
    target: origin,
    changeOrigin: true, // Host
    configure(proxy) {
      proxy.on("proxyReq", (request) => {
        if (request.getHeader("origin")) request.setHeader("origin", origin);
      });
    },
  };
}

export default defineConfig({
  plugins: [svelte(), iconSprite()],
  clearScreen: false,
  server: {
    port: 5180,
    strictPort: true,
    // tokens.css is imported from docs/design — the one checked-in source.
    fs: { allow: [repo] },
    headers: {
      // Offline invariant: no remote font, script or style, in dev as in the app.
      "Content-Security-Policy":
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self' ws:",
    },
    proxy: engine ? { "/v1": engineProxy(engine), "/session": engineProxy(engine) } : undefined,
  },
  build: {
    target: "chrome120",
    sourcemap: true,
    rollupOptions: {
      input: { main: resolve(__dirname, "index.html"), gallery: resolve(__dirname, "gallery.html") },
    },
  },
});
