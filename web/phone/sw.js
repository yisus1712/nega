// Nega: guarda la interfaz para que abra al instante. Los datos siempre van en vivo al PC.
const CACHE = "nega-v5";
const SHELL = ["/", "/static/style.css", "/static/app.js", "/static/icon.svg", "/static/icon-180.png", "/static/icon-192.png", "/static/icon-512.png", "/app.webmanifest"];
self.addEventListener("install", (e) => e.waitUntil(
  caches.open(CACHE).then((c) => Promise.allSettled(SHELL.map((u) => c.add(u)))).then(() => self.skipWaiting())
));
self.addEventListener("activate", (e) => e.waitUntil(
  caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== CACHE).map((k) => caches.delete(k)))).then(() => self.clients.claim())
));
self.addEventListener("fetch", (e) => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.pathname.startsWith("/api") || u.pathname === "/ws") return;
  e.respondWith(fetch(e.request).then((r) => { const c = r.clone(); caches.open(CACHE).then((x) => x.put(e.request, c)); return r; })
    .catch(() => caches.match(e.request)));
});
