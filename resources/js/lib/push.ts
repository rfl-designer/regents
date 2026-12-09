export type PushState = 'ready' | 'needs-install' | 'unsupported' | 'denied';

const SAVED = 'regents.push-subscription';

const isIos = () =>
    /iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);

const isInstalled = () =>
    window.matchMedia('(display-mode: standalone)').matches ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true;

/** What this browser can do now. The iPhone takes Web Push only from the app on the Home Screen. */
export function pushState(): PushState {
    if (isIos() && !isInstalled()) {
        return 'needs-install';
    }
    if (!('serviceWorker' in navigator) || !('PushManager' in window) || !('Notification' in window)) {
        return 'unsupported';
    }

    return Notification.permission === 'denied' ? 'denied' : 'ready';
}

export function browserName(): string {
    const agent = navigator.userAgent;
    const system = /iPhone|iPad/.test(agent)
        ? 'iPhone'
        : /Android/.test(agent)
          ? 'Android'
          : /Mac OS X/.test(agent)
            ? 'Mac'
            : /Windows/.test(agent)
              ? 'Windows'
              : /Linux/.test(agent)
                ? 'Linux'
                : '';
    const name = /Edg\//.test(agent)
        ? 'Edge'
        : /Firefox\//.test(agent)
          ? 'Firefox'
          : /Chrome\//.test(agent)
            ? 'Chrome'
            : /Safari\//.test(agent)
              ? 'Safari'
              : 'Navegador';

    return system ? `${name} no ${system}` : name;
}

function keyBytes(key: string): Uint8Array<ArrayBuffer> {
    const padded = key
        .replace(/-/g, '+')
        .replace(/_/g, '/')
        .padEnd(Math.ceil(key.length / 4) * 4, '=');

    return Uint8Array.from(atob(padded), (char) => char.charCodeAt(0));
}

/** Registers the worker once at the root scope. It asks nothing: the permission stays with the click of "Ativar neste navegador". */
export async function registerWorker(): Promise<ServiceWorkerRegistration | undefined> {
    if (!('serviceWorker' in navigator)) {
        return undefined;
    }

    return (
        (await navigator.serviceWorker.getRegistration('/')) ??
        (await navigator.serviceWorker.register('/sw.js', { scope: '/' }))
    );
}

/** Asks the permission (the click calls this, nothing else does) and takes the subscription of this browser. */
export async function subscribeHere(): Promise<{ endpoint: string; p256dh: string; auth: string; browser: string }> {
    // First, while the click still counts as a user gesture: Safari refuses the request after other awaits.
    if ((await Notification.requestPermission()) !== 'granted') {
        throw new Error('denied');
    }
    const registration = await registerWorker();
    if (!registration) {
        throw new Error('unsupported');
    }
    await navigator.serviceWorker.ready;
    const answer = await fetch('/push/key', { headers: { Accept: 'application/json' }, credentials: 'same-origin' });
    const { key } = (await answer.json()) as { key: string };
    const subscription = await registration.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: keyBytes(key),
    });
    const { endpoint, keys } = subscription.toJSON();

    return {
        endpoint: endpoint ?? subscription.endpoint,
        p256dh: keys?.p256dh ?? '',
        auth: keys?.auth ?? '',
        browser: browserName(),
    };
}

/** The server row that this browser made, to mark it in the list and to leave the subscription when it is revoked. */
export function savedId(): number | null {
    try {
        const id = Number(localStorage.getItem(SAVED));

        return id > 0 ? id : null;
    } catch {
        return null;
    }
}

export function saveId(id: number | null) {
    try {
        if (id === null) {
            localStorage.removeItem(SAVED);
        } else {
            localStorage.setItem(SAVED, String(id));
        }
    } catch {
        // The mark is a convenience; the list works without it.
    }
}

/**
 * The shell mounts with a browser that already has the permission: sends its current subscription again and keeps the
 * id of the row. The server upserts by endpoint, so this is safe to repeat; it also heals a subscription the push
 * service rotated. It never asks for the permission.
 */
export async function syncSubscription() {
    if (!('Notification' in window) || Notification.permission !== 'granted') {
        return;
    }
    const registration = await navigator.serviceWorker?.getRegistration('/');
    const subscription = await registration?.pushManager?.getSubscription();
    if (!subscription) {
        return;
    }
    const { endpoint, keys } = subscription.toJSON();
    const answer = await fetch('/push/subscriptions', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
        body: JSON.stringify({
            endpoint: endpoint ?? subscription.endpoint,
            p256dh: keys?.p256dh ?? '',
            auth: keys?.auth ?? '',
            browser: browserName(),
        }),
    });
    if (answer.ok) {
        saveId(((await answer.json()) as { subscription: { id: number } }).subscription.id);
    }
}

/** Logs out and takes this browser out of the push list first: the server drops the endpoint, then the browser unsubscribes. */
export async function logoutHere(logout: (url: string, done: () => void) => void) {
    let endpoint: string | undefined;
    try {
        const registration = await navigator.serviceWorker?.getRegistration('/');
        endpoint = (await registration?.pushManager.getSubscription())?.endpoint;
    } catch {
        // No subscription to name: the logout goes on without it.
    }
    saveId(null);
    logout(
        endpoint ? `/logout?endpoint=${encodeURIComponent(endpoint)}` : '/logout',
        () => void leaveHere().catch(() => undefined),
    );
}

export async function leaveHere() {
    const registration = await navigator.serviceWorker?.getRegistration('/');
    await (await registration?.pushManager.getSubscription())?.unsubscribe();
}
