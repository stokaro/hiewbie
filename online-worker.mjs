// The editor and its WebAssembly execute in the browser. This edge Worker
// only serves the packaged static application and applies hosting headers.
const contentSecurityPolicy = (connect) => [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self'",
  "style-src 'self'",
  "font-src 'self'",
  "img-src 'self' data:",
  `connect-src ${connect}`,
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-ancestors 'none'",
].join("; ");
// The editor's worker sends the requests that the user allows an extension.
// The page itself never connects to another server.
// A policy cannot name an IPv6 address.
const extensionServers = "'self' https: http://localhost:* http://127.0.0.1:*";
const securityHeaders = Object.freeze({
  "Content-Security-Policy": contentSecurityPolicy("'self'"),
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
  "Referrer-Policy": "no-referrer",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
});

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    let response;
    if (url.hostname === "online.hiewbie.com" && url.protocol === "http:") {
      url.protocol = "https:";
      response = Response.redirect(url.toString(), 308);
    } else if (request.method !== "GET" && request.method !== "HEAD") {
      response = new Response("Method not allowed\n", {
        status: 405,
        headers: { Allow: "GET, HEAD", "Content-Type": "text/plain; charset=utf-8" },
      });
    } else {
      response = await env.ASSETS.fetch(request);
    }

    const headers = new Headers(response.headers);
    for (const [name, value] of Object.entries(securityHeaders)) headers.set(name, value);
    if (url.pathname === "/worker.mjs") {
      headers.set("Content-Security-Policy", contentSecurityPolicy(extensionServers));
    }
    if (url.protocol === "https:") headers.set("Strict-Transport-Security", "max-age=31536000");
    if (url.hostname.endsWith(".workers.dev")) headers.set("X-Robots-Tag", "noindex");

    if (response.status === 200 || response.status === 304) {
      // These filenames are stable across builds. Revalidate each use instead
      // of retaining an old module while fetching a new WASM binary.
      headers.set("Cache-Control", "public, max-age=0, must-revalidate");
      if (url.pathname.endsWith(".wasm")) headers.set("Content-Type", "application/wasm");
      if (url.pathname.endsWith(".mjs")) headers.set("Content-Type", "text/javascript; charset=utf-8");
      if (url.pathname === "/build-info.json") headers.set("Content-Type", "application/json; charset=utf-8");
    } else if (response.status >= 400) {
      headers.set("Cache-Control", "no-store");
    }

    // Preserve the Assets stream, ETag and conditional status without buffering
    // the WASM or accepting user-file uploads at the edge.
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  },
};
