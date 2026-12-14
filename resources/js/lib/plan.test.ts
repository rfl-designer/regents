import { expect, test } from 'vite-plus/test';

import { holdUnsaved, settleDrafts, trackDraft } from '@/lib/plan';

test('a round waits for the typed texts and for the draft writes on the way', async () => {
    const order: string[] = [];
    let finish = () => {};
    void trackDraft(
        new Promise<boolean>((resolve) => {
            finish = () => {
                order.push('radio saved');
                resolve(true);
            };
        }),
    );
    holdUnsaved(7, async () => {
        order.push('text saved');
        return true;
    });
    holdUnsaved(8, async () => {
        order.push('never');
        return true;
    });
    holdUnsaved(8, null);

    const settled = settleDrafts().then((ok) => order.push(ok ? 'round sent' : 'stopped'));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order).toEqual(['text saved']);
    finish();
    await settled;

    expect(order).toEqual(['text saved', 'radio saved', 'round sent']);
});

test('a failed draft save stops the round', async () => {
    void trackDraft(Promise.resolve(true));
    holdUnsaved(9, async () => false);

    expect(await settleDrafts()).toBe(false);
    expect(await settleDrafts()).toBe(true);
});
