import { expect, test } from 'vite-plus/test';

import { queryParam, withQuery } from '@/lib/query';

test('the hash of a search link is not part of the message id', () => {
    expect(queryParam('/workspaces/1/channels/32?message=352#message-352', 'message')).toBe('352');
    expect(queryParam('/workspaces/1/channels/32?view=board#message-9', 'view')).toBe('board');
});

test('a missing parameter is null', () => {
    expect(queryParam('/workspaces/1/channels/32', 'message')).toBeNull();
});

test('a change keeps the other parameters, takes a null one out and drops the hash', () => {
    expect(withQuery('/workspaces/1/agents/7?tab=runs&page=3#x', { status: 'failed', page: null })).toBe(
        '/workspaces/1/agents/7?tab=runs&status=failed',
    );
    expect(withQuery('/workspaces/1/agents/7?tab=runs', { tab: null })).toBe('/workspaces/1/agents/7');
});
