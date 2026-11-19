// The dev server's proxy to the engine (web/vite.config.ts), and the one rule it carries.
//
// The engine answers only requests whose `Origin` is its own (`http://<its Host>`, ENGINE-API §1) —
// that is its CSRF and rebinding defence, and it is not relaxed for development. In a debug
// window the page's origin is the dev server's, so a write would arrive with the dev server's
// origin and be refused. The proxy therefore applies the **same rule one hop out** and then
// translates:
//
//   - `Origin` equal to `http://<the Host this request addressed>` — the page the dev server itself
//     served — is presented to the engine as the engine's own origin;
//   - any other `Origin` (another site, another port, `null`) is forwarded exactly as it came, and
//     the engine refuses it;
//   - no `Origin` stays none (the engine refuses a cookie write without one).
//
// Vite's own host check (`server.allowedHosts`, on by default) refuses a `Host` that is not
// `localhost` or an IP address, which is the rebinding half of the rule.

/**
 * The `Origin` to send the engine for a request the dev server received, or `undefined` to leave
 * the header as it is.
 * @param {{ host?: string, origin?: string }} headers the incoming request's headers
 * @param {string} engine the engine's origin, `http://127.0.0.1:<port>`
 * @returns {string | undefined}
 */
export function originForEngine(headers, engine) {
  const { host, origin } = headers;
  if (!host || !origin) return undefined;
  return origin.toLowerCase() === `http://${host.toLowerCase()}` ? engine : undefined;
}

/**
 * Vite `server.proxy` entries for the engine's two paths.
 * @param {string} engine the engine's origin, `http://127.0.0.1:<port>`
 */
export function engineProxy(engine) {
  const entry = {
    target: engine,
    // `Host` becomes the engine's own, which its Host check requires.
    changeOrigin: true,
    configure(proxy) {
      proxy.on("proxyReq", (proxyReq, req) => {
        const origin = originForEngine(req.headers, engine);
        if (origin) proxyReq.setHeader("origin", origin);
      });
    },
  };
  return { "/v1": entry, "/session": entry };
}
