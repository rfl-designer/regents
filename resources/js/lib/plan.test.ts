import { expect, test } from 'vite-plus/test';

import { holdUnsaved, settleDrafts, trackDraft } from '@/lib/plan';

test('a round waits for the typed texts and for the draft writes on the way', async () => {
    const order: string[] = [];
    let finish = () => {};
    void trackDraft(
        5,
        new Promise<boolean>((resolve) => {
            finish = () => {
                order.push('radio saved');
                resolve(true);
            };
        }),
        async () => true,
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

test('a failed draft save stops the round and the next round retries it', async () => {
    const saved: string[] = [];
    void trackDraft(1, Promise.resolve(true), async () => true);
    let fails = true;
    const write = async () => {
        if (fails) {
            return false;
        }
        saved.push('answer 2');
        return true;
    };
    const save = (): Promise<boolean> => trackDraft(2, write(), save);
    void save();

    expect(await settleDrafts()).toBe(false);
    expect(await settleDrafts()).toBe(false);
    fails = false;
    expect(await settleDrafts()).toBe(true);
    expect(saved).toEqual(['answer 2']);
    expect(await settleDrafts()).toBe(true);
});

test('a newer save of the node replaces the failed one', async () => {
    const saved: string[] = [];
    void trackDraft(3, Promise.resolve(false), async () => {
        saved.push('old');
        return true;
    });
    await settleDrafts();
    holdUnsaved(3, async () => {
        saved.push('new');
        return true;
    });

    expect(await settleDrafts()).toBe(true);
    expect(saved).toEqual(['new']);
});
