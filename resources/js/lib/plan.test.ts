import { expect, test } from 'vite-plus/test';

import { holdUnsaved, settleDrafts, trackDraft } from '@/lib/plan';

test('a round waits for the typed texts and for the draft writes on the way', async () => {
    const order: string[] = [];
    let finish = () => {};
    void trackDraft(
        new Promise<void>((resolve) => {
            finish = () => {
                order.push('radio saved');
                resolve();
            };
        }),
    );
    holdUnsaved(7, async () => {
        order.push('text saved');
    });
    holdUnsaved(8, async () => {
        order.push('never');
    });
    holdUnsaved(8, null);

    const settled = settleDrafts().then(() => order.push('round sent'));
    await Promise.resolve();
    expect(order).toEqual(['text saved']);
    finish();
    await settled;

    expect(order).toEqual(['text saved', 'radio saved', 'round sent']);
});
