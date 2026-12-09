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
            actions: Array.isArray(push.actions) ? push.actions : [],
            data: { url: push.url || '/', decisionUrl: push.decision_url },
        }),
    );
});

const DECISIONS = {
    approve: { decision: 'approve_once', title: 'Aprovado' },
    reject: { decision: 'reject', title: 'Rejeitado' },
};

function openCard(url) {
    return self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((windows) => {
        const open = windows.find((client) => new URL(client.url).origin === self.location.origin);
        if (open) {
            return open.focus().then((client) => client.navigate(url));
        }

        return self.clients.openWindow(url);
    });
}

// The session cookie authorizes the POST. Browsers send Sec-Fetch-Site: same-origin on this fetch, which is enough for
// the server; the XSRF-TOKEN cookie is a fallback where the header is missing. The push payload never holds a token.
async function xsrfHeader() {
    try {
        const cookie = await self.cookieStore?.get('XSRF-TOKEN');

        return cookie ? { 'X-XSRF-TOKEN': decodeURIComponent(cookie.value) } : {};
    } catch {
        return {};
    }
}

async function decide(notification, choice) {
    try {
        const response = await fetch(notification.data.decisionUrl, {
            method: 'POST',
            credentials: 'same-origin',
            signal: AbortSignal.timeout(8000),
            headers: { Accept: 'application/json', 'Content-Type': 'application/json', ...(await xsrfHeader()) },
            body: JSON.stringify({ decision: choice.decision }),
        });

        return response.ok;
    } catch {
        return false;
    }
}

self.addEventListener('notificationclick', (event) => {
    const notification = event.notification;
    notification.close();
    const url = new URL(notification.data?.url || '/', self.location.origin).href;
    const choice = DECISIONS[event.action];

    if (!choice || !notification.data?.decisionUrl) {
        event.waitUntil(openCard(url));

        return;
    }

    event.waitUntil(
        decide(notification, choice).then((decided) => {
            if (!decided) {
                return openCard(url);
            }

            return self.registration.showNotification(choice.title, {
                tag: notification.tag,
                silent: true,
                icon: '/icons/icon-192.png',
                badge: '/icons/badge-96.png',
                data: { url },
            });
        }),
    );
});
