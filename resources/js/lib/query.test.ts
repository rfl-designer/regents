import { expect, test } from 'vite-plus/test';

import { queryParam } from '@/lib/query';

test('the hash of a search link is not part of the message id', () => {
    expect(queryParam('/workspaces/1/channels/32?message=352#message-352', 'message')).toBe('352');
    expect(queryParam('/workspaces/1/channels/32?view=board#message-9', 'view')).toBe('board');
});

test('a missing parameter is null', () => {
    expect(queryParam('/workspaces/1/channels/32', 'message')).toBeNull();
});
