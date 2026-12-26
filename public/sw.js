// Minimal service worker so the app qualifies as installable; network-only for now.
// shortcut: no offline cache yet; add a versioned cache when offline use is needed.
self.addEventListener('install', () => {
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener('fetch', () => {
  // Default network fetch; intentionally no respondWith and no cache.
});
