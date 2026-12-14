import { expect, test } from 'vite-plus/test';

import { badgeTitle, dotCount, sumBadges, sumMentions, unreadBadge } from '@/lib/badges';

test('the count goes in the title, and a long count stays inside the dot', () => {
    expect(badgeTitle(3)).toBe('(3) Regents');
    expect(dotCount(7)).toBe('7');
    expect(dotCount(100)).toBe('99+');
});

test('a channel counts its unread messages, in the accent tone only when one mentions the member', () => {
    expect(unreadBadge('all', 7, 0)).toEqual({ count: 7, mentions: 0, tone: 'quiet' });
    expect(unreadBadge('all', 12, 2)).toEqual({ count: 12, mentions: 2, tone: 'accent' });
    expect(unreadBadge('all', 0, 0)).toBeNull();
});

test('a channel at the mentions level still counts every unread message, and a muted one shows nothing', () => {
    expect(unreadBadge('mentions', 30, 1)).toEqual({ count: 30, mentions: 1, tone: 'accent' });
    expect(unreadBadge('mentions', 7, 0)).toEqual({ count: 7, mentions: 0, tone: 'quiet' });
    expect(unreadBadge('nothing', 5, 1)).toBeNull();
});

test('a direct message always counts in the accent tone', () => {
    expect(unreadBadge('all', 4, 0, true)).toEqual({ count: 4, mentions: 0, tone: 'accent' });
});

test('the icon of a section sums the badges of its conversations', () => {
    expect(sumBadges([unreadBadge('all', 7, 0), null, unreadBadge('mentions', 30, 1)])).toEqual({
        count: 37,
        mentions: 1,
        tone: 'accent',
    });
    expect(sumBadges([unreadBadge('all', 7, 0)])?.tone).toBe('quiet');
    expect(sumBadges([null])).toBeNull();
});

test('the icon of the channels counts only the mentions, and shows nothing without one', () => {
    expect(
        sumMentions([unreadBadge('all', 12, 2), unreadBadge('mentions', 30, 1), unreadBadge('all', 250, 0)]),
    ).toEqual({
        count: 3,
        mentions: 3,
        tone: 'accent',
    });
    expect(sumMentions([unreadBadge('all', 7, 0), unreadBadge('nothing', 5, 1)])).toBeNull();
});
