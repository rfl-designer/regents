/** The title of the tab while something waits: `(3) Regents`. */
export function badgeTitle(total: number): string {
    return `(${total}) Regents`;
}

/** The number in a dot: a long count stays inside it. */
export function dotCount(count: number): string {
    return count > 99 ? '99+' : String(count);
}

/**
 * The count of unread `Message`s beside a conversation, or `null` when there is none to show. The level of notification
 * changes the tone, not the count: "mentions" (the default of a channel) still counts every unread `Message`, and only
 * a muted conversation shows nothing. The accent tone says that something waits for the `Member`: a mention, or any
 * `Message` of a `DirectMessage`.
 */
export type UnreadBadge = { count: number; mentions: number; tone: 'accent' | 'quiet' };

export function unreadBadge(
    level: 'all' | 'mentions' | 'nothing',
    unread: number,
    mentions: number,
    direct = false,
): UnreadBadge | null {
    if (level === 'nothing' || unread <= 0) {
        return null;
    }

    return { count: unread, mentions, tone: direct || mentions > 0 ? 'accent' : 'quiet' };
}

/** The sum of the badges of a section, for its icon in the collapsed sidebar. */
export function sumBadges(badges: (UnreadBadge | null)[]): UnreadBadge | null {
    const shown = badges.filter((badge) => badge !== null);
    if (shown.length === 0) {
        return null;
    }

    return {
        count: shown.reduce((sum, badge) => sum + badge.count, 0),
        mentions: shown.reduce((sum, badge) => sum + badge.mentions, 0),
        tone: shown.some((badge) => badge.tone === 'accent') ? 'accent' : 'quiet',
    };
}

/** The mentions of a section, for its icon in the collapsed sidebar: the channels count only what mentions the `Member`. */
export function sumMentions(badges: (UnreadBadge | null)[]): UnreadBadge | null {
    const mentions = badges.reduce((sum, badge) => sum + (badge?.mentions ?? 0), 0);

    return mentions > 0 ? { count: mentions, mentions, tone: 'accent' } : null;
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
