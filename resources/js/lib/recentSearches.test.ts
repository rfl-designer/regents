import { expect, test } from 'vite-plus/test';

import { withRecent } from '@/lib/recentSearches';

test('a search goes first, once, and the list keeps five', () => {
    const list = ['a', 'b', 'c', 'd', 'e'];

    expect(withRecent(list, '  c ')).toEqual(['c', 'a', 'b', 'd', 'e']);
    expect(withRecent(list, 'f')).toEqual(['f', 'a', 'b', 'c', 'd']);
});

test('an empty search changes nothing', () => {
    expect(withRecent(['a'], '   ')).toEqual(['a']);
});
