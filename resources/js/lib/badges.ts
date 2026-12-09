/** The title of the tab while something waits: `(3) Regents`. */
export function badgeTitle(total: number): string {
    return `(${total}) Regents`;
}

/** The number in a dot: a long count stays inside it. */
export function dotCount(count: number): string {
    return count > 99 ? '99+' : String(count);
}

/** The app icon badge, where the browser has one (the installed app on a phone or a desktop). */
export function setAppBadge(total: number) {
    const nav = navigator as Navigator & {
        setAppBadge?: (n: number) => Promise<void>;
        clearAppBadge?: () => Promise<void>;
    };
    const done = total > 0 ? nav.setAppBadge?.(total) : nav.clearAppBadge?.();
    done?.catch(() => {});
}

/**
 * Closes the notifications of a conversation on this device: the pushes of its `Message`s (tag `channel-<id>`) and the
 * approval requests that open in it. Each device closes its own; nothing is sent to the others.
 */
export async function closeNotificationsOf(channelId: number) {
    try {
        const registration = await navigator.serviceWorker?.getRegistration('/');
        if (!registration) {
            return;
        }
        const here = new RegExp(`/channels/${channelId}(?:[?#]|$)`);
        const shown = await registration.getNotifications();
        for (const notification of shown) {
            const mine =
                notification.tag === `channel-${channelId}` ||
                (notification.tag.startsWith('approval-') && here.test(String(notification.data?.url ?? '')));
            if (mine) {
                notification.close();
            }
        }
    } catch {
        // The notifications are a convenience; the conversation opens without them.
    }
}
