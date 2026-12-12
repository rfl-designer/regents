import type { SyntheticEvent } from 'react';
import { expect, test } from 'vite-plus/test';

import { isOutside, ownClose } from '@/lib/dialogs';

const box = { left: 100, right: 500, top: 0, bottom: 800 };

test('a click left of the drawer is on the backdrop', () => {
    expect(isOutside(box, 40, 300)).toBe(true);
});

test('a click inside the drawer, on its edge too, is not on the backdrop', () => {
    expect(isOutside(box, 300, 300)).toBe(false);
    expect(isOutside(box, 100, 0)).toBe(false);
});

const event = (target: object, currentTarget: object) =>
    ({ target, currentTarget }) as unknown as SyntheticEvent<HTMLDialogElement>;

test('the close of the drawer itself closes it', () => {
    const drawer = {};
    let closed = 0;
    ownClose(() => closed++)(event(drawer, drawer));
    expect(closed).toBe(1);
});

test('the close of a nested viewer does not close the drawer', () => {
    let closed = 0;
    ownClose(() => closed++)(event({}, {}));
    expect(closed).toBe(0);
});
