const CACHE = 'rainbow-noise-v18';
const ASSETS = [
  './',
  './style.css?v=17',
  './app.mjs?v=17',
  './dsp.mjs',
  './share.mjs',
  './log.mjs',
  './boot.js',
  './analytics.mjs',
  './worklet.mjs',
  './manifest.webmanifest',
  './icon.svg',
  './icon-192.png',
  './icon-512.png',
  './icon-maskable-192.png',
  './icon-maskable-512.png',
  './fonts/Figtree.woff2',
  './fonts/AtkinsonHyperlegibleNext.woff2',
  './fonts/OpenDyslexic.woff2'
];

self.addEventListener('install', event => {
  event.waitUntil(
    caches.open(CACHE)
      .then(cache => cache.addAll(ASSETS))
  );
});

// An update waits here until the page asks for it. Change CACHE with every
// release, or open apps are not told there is one.
self.addEventListener('message', event => {
  if (event.data?.type === 'skip-waiting') self.skipWaiting();
});

self.addEventListener('activate', event => {
  event.waitUntil(
    caches.keys()
      .then(keys => Promise.all(keys.filter(key => key !== CACHE).map(key => caches.delete(key))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', event => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  const fromNetwork = () => fetch(request).then(response => {
    if (response && response.ok && response.type === 'basic') {
      const copy = response.clone();
      caches.open(CACHE).then(cache => cache.put(request, copy));
    }
    return response;
  });

  // Fonts and icons rarely change, so the cached copy is used; change CACHE when
  // one does. Code comes from the network first, so updates arrive.
  if (/\.(woff2|png|svg)$/.test(url.pathname)) {
    event.respondWith(caches.match(request).then(hit => hit || fromNetwork()));
    return;
  }
  event.respondWith(
    fromNetwork().catch(() => caches.match(request, { ignoreSearch: request.mode === 'navigate' }))
  );
});
