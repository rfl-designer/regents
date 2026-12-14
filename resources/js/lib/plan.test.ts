import { expect, test } from 'vite-plus/test';

import { holdUnsaved, planReads, sendDraft, settleDrafts, trackDraft, writing } from '@/lib/plan';

const later = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A write the test finishes by hand. */
function pending(order: string[], name: string) {
    let finish = (_ok: boolean) => {};
    const start = () =>
        new Promise<boolean>((resolve) => {
            order.push(`${name} started`);
            finish = (ok) => {
                order.push(`${name} ${ok ? 'saved' : 'failed'}`);
                resolve(ok);
            };
        });

    return { start, finish: (ok: boolean) => finish(ok) };
}

test('a round waits for the typed texts and for the draft writes on the way', async () => {
    const order: string[] = [];
    const radio = pending(order, 'radio');
    void trackDraft('a', 5, radio.start, async () => true);
    holdUnsaved('a', 7, async () => {
        order.push('text saved');
        return true;
    });
    holdUnsaved('a', 8, async () => {
        order.push('never');
        return true;
    });
    holdUnsaved('a', 8, null);

    const settled = settleDrafts('a').then((ok) => order.push(ok ? 'round sent' : 'stopped'));
    await later();
    expect(order).toEqual(['text saved', 'radio started']);
    radio.finish(true);
    await settled;

    expect(order).toEqual(['text saved', 'radio started', 'radio saved', 'round sent']);
});

test('a failed draft save stops the round and the next round retries it', async () => {
    const saved: string[] = [];
    void trackDraft(
        'retry',
        1,
        async () => true,
        async () => true,
    );
    let fails = true;
    const write = async () => {
        if (fails) {
            return false;
        }
        saved.push('answer 2');
        return true;
    };
    const save = (): Promise<boolean> => trackDraft('retry', 2, write, save);
    void save();

    expect(await settleDrafts('retry')).toBe(false);
    expect(await settleDrafts('retry')).toBe(false);
    fails = false;
    expect(await settleDrafts('retry')).toBe(true);
    expect(saved).toEqual(['answer 2']);
    expect(await settleDrafts('retry')).toBe(true);
});

test('a newer save of the node replaces the failed one', async () => {
    const saved: string[] = [];
    void trackDraft(
        'newer',
        3,
        async () => false,
        async () => {
            saved.push('old');
            return true;
        },
    );
    await settleDrafts('newer');
    holdUnsaved('newer', 3, async () => {
        saved.push('new');
        return true;
    });

    expect(await settleDrafts('newer')).toBe(true);
    expect(saved).toEqual(['new']);
});

test('the writes of one node go in order, so a clear made during a save wins', async () => {
    const order: string[] = [];
    const put = pending(order, 'option');
    const clear = pending(order, 'clear');
    void trackDraft('order', 4, put.start, async () => true);
    expect(writing(4)).toBe(true);
    void trackDraft('order', 4, clear.start, async () => true);

    const settled = settleDrafts('order');
    await later();
    expect(order).toEqual(['option started']);
    put.finish(true);
    await later();
    clear.finish(true);

    expect(await settled).toBe(true);
    expect(order).toEqual(['option started', 'option saved', 'clear started', 'clear saved']);
    expect(writing(4)).toBe(false);
});

test('a failed draft of another Quadro does not hold the round', async () => {
    const retried: string[] = [];
    void trackDraft(
        'a',
        10,
        async () => false,
        async () => {
            retried.push('a');
            return false;
        },
    );
    await later();
    void trackDraft(
        'b',
        11,
        async () => true,
        async () => true,
    );

    expect(await settleDrafts('b')).toBe(true);
    expect(retried).toEqual([]);
    expect(await settleDrafts('a')).toBe(false);
    expect(retried).toEqual(['a']);
});

test('a failed clear after a saved option retries the clear, so the removed answer stays out', async () => {
    const server: { draft: string | null } = { draft: null };
    void sendDraft('clear', 20, async () => {
        server.draft = 'B';
        return true;
    });
    let deletes = 0;
    void sendDraft('clear', 20, async () => {
        deletes += 1;
        if (deletes === 1) {
            return false;
        }
        server.draft = null;
        return true;
    });

    expect(await settleDrafts('clear')).toBe(false);
    expect(server.draft).toBe('B');
    expect(await settleDrafts('clear')).toBe(true);
    expect(deletes).toBe(2);
    expect(server.draft).toBeNull();
});

test('a read that started before a newer read or an action answered is dropped', () => {
    const reads = planReads();
    const slow = reads.start();
    const fast = reads.start();
    expect(reads.current(slow)).toBe(false);
    expect(reads.current(fast)).toBe(true);

    const before = reads.start();
    reads.supersede();
    expect(reads.current(before)).toBe(false);
    expect(reads.current(reads.start())).toBe(true);
});
