// The Regents service worker: shows each Web Push and opens its conversation on a click.

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));

self.addEventListener('push', (event) => {
    const push = event.data ? event.data.json() : {};
    const title = push.title || 'Regents';
    event.waitUntil(
        self.registration.showNotification(title, {
            body: push.body || '',
            tag: push.tag,
            renotify: Boolean(push.tag),
            requireInteraction: Boolean(push.urgent),
            silent: Boolean(push.silent),
            icon: '/icons/icon-192.png',
            badge: '/icons/badge-96.png',
            timestamp: push.at ? Date.parse(push.at) : Date.now(),
            data: { url: push.url || '/' },
        }),
    );
});

self.addEventListener('notificationclick', (event) => {
    event.notification.close();
    const url = new URL(event.notification.data?.url || '/', self.location.origin).href;
    event.waitUntil(
        self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((windows) => {
            const open = windows.find((client) => new URL(client.url).origin === self.location.origin);
            if (open) {
                return open.focus().then((client) => client.navigate(url));
            }

            return self.clients.openWindow(url);
        }),
    );
});
