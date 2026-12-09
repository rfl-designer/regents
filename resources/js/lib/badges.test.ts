import { expect, test } from 'vite-plus/test';

import { badgeTitle, dotCount } from '@/lib/badges';

test('the count goes in the title, and a long count stays inside the dot', () => {
    expect(badgeTitle(3)).toBe('(3) Regents');
    expect(dotCount(7)).toBe('7');
    expect(dotCount(100)).toBe('99+');
});
