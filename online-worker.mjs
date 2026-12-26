// The editor and its WebAssembly execute in the browser. This edge Worker
// only serves the packaged static application and the documentation, and
// applies hosting headers.
const documentationHost = "docs.hiewbie.com";
// The folder of the documentation in the assets. It has a folder for each
// version, and the home page and the files that all versions share.
const documentationFolder = "/docs";
const documentationShared = ["/", "/versions.json", "/version-picker.js", "/version-picker.css"];
const documentationVersion = /^\/(edge|latest|v\d+\.\d+\.\d+)(\/.*)?$/;
// The version that an address without one opens.
const documentationDefault = "edge";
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

// The documentation has its own origin. Its pages are static and have small
// inline scripts for the theme and the menu. Its search runs WebAssembly, and
// the question on the start page is a form that opens the key lookup.
const documentationHeaders = Object.freeze({
  "Content-Security-Policy": [
    "default-src 'self'",
    "script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data:",
    "font-src 'self' data:",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
  ].join("; "),
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Referrer-Policy": "no-referrer",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
});

function moved(url, pathname) {
  const target = new URL(url);
  target.pathname = pathname;
  return Response.redirect(target.toString(), 302);
}

async function documentation(request, url, assets) {
  const [, version, rest = "/"] = documentationVersion.exec(url.pathname) ?? [];
  if (!version && !documentationShared.includes(url.pathname)) {
    return moved(url, `/${documentationDefault}${url.pathname}`);
  }
  const asset = new URL(url);
  const versions = async () => {
    const list = new URL(`${documentationFolder}/versions.json`, url);
    return (await assets.fetch(new Request(list))).json();
  };
  if (version === "latest") return moved(url, `/${(await versions()).latest}${rest}`);
  asset.pathname = documentationFolder + url.pathname;
  const response = await assets.fetch(new Request(asset, request));
  const location = response.headers.get("Location");
  if (location) {
    // Assets add the final slash of a page. Their answer names the folder.
    const target = new URL(location, asset);
    target.pathname = target.pathname.slice(documentationFolder.length);
    return Response.redirect(target.toString(), 308);
  }
  if (response.status !== 404) return response;
  if (version !== documentationDefault) {
    // A release without a site leads to its files in the repository.
    const release = (await versions()).versions.find(({ slug }) => slug === version);
    if (release?.url) return Response.redirect(release.url, 302);
  }
  // The page of the version keeps its menu. A version without a site has none.
  let page;
  for (const folder of new Set([version ?? documentationDefault, documentationDefault])) {
    asset.pathname = `${documentationFolder}/${folder}/404`;
    page = await assets.fetch(new Request(asset, { method: request.method }));
    if (page.ok) break;
  }
  return new Response(page.body, { status: 404, headers: page.headers });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const documented = url.hostname === documentationHost;
    let response;
    if ((documented || url.hostname === "online.hiewbie.com") && url.protocol === "http:") {
      url.protocol = "https:";
      response = Response.redirect(url.toString(), 308);
    } else if (request.method !== "GET" && request.method !== "HEAD") {
      response = new Response("Method not allowed\n", {
        status: 405,
        headers: { Allow: "GET, HEAD", "Content-Type": "text/plain; charset=utf-8" },
      });
    } else if (documented) {
      response = await documentation(request, url, env.ASSETS);
    } else if (url.pathname === documentationFolder || url.pathname.startsWith(`${documentationFolder}/`)) {
      // A path such as //example.com must not become a host.
      const target = new URL(`https://${documentationHost}`);
      target.pathname = url.pathname.slice(documentationFolder.length);
      response = Response.redirect(target.toString(), 308);
    } else {
      response = await env.ASSETS.fetch(request);
    }

    const headers = new Headers(response.headers);
    for (const [name, value] of Object.entries(documented ? documentationHeaders : securityHeaders)) headers.set(name, value);
    if (!documented && url.pathname === "/worker.mjs") {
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
