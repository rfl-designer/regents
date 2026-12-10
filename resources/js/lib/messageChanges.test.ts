import { describe, expect, it } from 'vite-plus/test';

import { applyChange } from '@/lib/messageChanges';
import type { MessageChange, MessagePayload } from '@/types/messages';

const message = (over: Partial<MessagePayload> = {}) =>
    ({ id: 1, body: 'antes', edited_at: null, deleted_at: null, attachments: [], ...over }) as MessagePayload;
const change = (over: Partial<MessageChange> = {}): MessageChange => ({
    id: 1,
    channel_id: 1,
    body: 'depois',
    edited_at: '2026-12-16T10:00:00Z',
    deleted_at: null,
    attachments: [],
    ...over,
});

describe('applyChange', () => {
    it('applies an edit and keeps the object when there is nothing to apply', () => {
        const original = message();

        expect(applyChange(original, change())).toMatchObject({ body: 'depois', edited_at: '2026-12-16T10:00:00Z' });
        expect(applyChange(original, undefined)).toBe(original);
    });

    it('ignores an edit older than the one the page holds', () => {
        const held = message({ body: 'mais novo', edited_at: '2026-12-16T11:00:00Z' });

        expect(applyChange(held, change())).toBe(held);
    });

    it('a deletion is final', () => {
        const gone = applyChange(message(), change({ body: '', deleted_at: '2026-12-16T12:00:00Z' }));

        expect(gone.deleted_at).toBe('2026-12-16T12:00:00Z');
        expect(applyChange(gone, change())).toBe(gone);
    });
});
