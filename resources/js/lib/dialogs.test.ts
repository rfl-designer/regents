import type { SyntheticEvent } from 'react';
import { expect, test } from 'vite-plus/test';

import { closeOnBackdrop, isOutside, ownClose } from '@/lib/dialogs';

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

test('the drawer reports its close only when its exit ends, so its parent does not cut it', async () => {
    let finish = () => {};
    const exit = { effect: { target: null as unknown }, finished: new Promise<void>((resolve) => (finish = resolve)) };
    const spin = { effect: { target: {} }, finished: new Promise<void>(() => {}) };
    const drawer = { getAnimations: () => [exit, spin] };
    exit.effect.target = drawer;
    let closed = 0;
    ownClose(() => closed++)(event(drawer, drawer));
    await Promise.resolve();
    expect(closed).toBe(0);
    finish();
    await new Promise((resolve) => setTimeout(resolve));
    expect(closed).toBe(1);
});

// A model of the Task drawer with its "⋯" menu (a popover) and a sheet over it, driven through the real handlers.
// Every sequence of up to four pointer, menu and close events is run against a spec written apart from the code.
type Layer = 'drawer' | 'sheet';
type Point = 'outside' | 'drawer' | 'sheet';
type Step =
    | { kind: 'down' | 'click'; at: Point }
    | { kind: 'open-sheet' }
    | { kind: 'close-sheet' }
    | { kind: 'open-menu' };

const BOXES: Record<Layer, Box> = {
    drawer: { left: 100, right: 500, top: 0, bottom: 800 },
    sheet: { left: 100, right: 500, top: 400, bottom: 800 },
};
const POINTS: Record<Point, [number, number]> = { outside: [40, 300], drawer: [300, 100], sheet: [300, 600] };
type Box = { left: number; right: number; top: number; bottom: number };

function world() {
    const open = { drawer: true, sheet: false, menu: false };
    const drawerClosed: string[] = [];
    const content = {};
    const element = (layer: Layer) => ({
        layer,
        getBoundingClientRect: () => BOXES[layer],
        requestClose: () => close(layer),
        querySelector: (selector: string) =>
            layer === 'drawer' && selector === ':popover-open' && open.menu ? {} : null,
    });
    const drawer = element('drawer');
    const sheet = element('sheet');
    const onDrawerClose = ownClose(() => (open.drawer = false));
    // The `close` of the sheet bubbles through React to the drawer's handler, as a nested `<dialog>` does.
    function close(layer: Layer) {
        open[layer] = false;
        open.menu = false;
        const target = layer === 'drawer' ? drawer : sheet;
        if (layer === 'drawer') {
            drawerClosed.push('drawer');
        }
        onDrawerClose({ target, currentTarget: drawer } as unknown as SyntheticEvent<HTMLDialogElement>);
    }
    function dispatch(kind: 'down' | 'click', at: Point) {
        const top: Layer = open.sheet ? 'sheet' : 'drawer';
        const [clientX, clientY] = POINTS[at];
        const inside = !isOutside(BOXES[top], clientX, clientY);
        const target = inside ? content : top === 'sheet' ? sheet : drawer;
        const path = top === 'sheet' ? [sheet, drawer] : [drawer];
        // Light dismiss: the menu closes when the press outside it ends, before the click reaches the dialog.
        if (kind === 'click') {
            open.menu = false;
        }
        for (const currentTarget of path) {
            const event = { target, currentTarget, clientX, clientY } as never;
            if (kind === 'down') {
                closeOnBackdrop.onPointerDown(event);
            } else {
                closeOnBackdrop.onClick(event);
            }
        }
        return { top, inside };
    }
    return { open, dispatch, close };
}

function* sequences(length: number): Generator<Step[]> {
    const steps: Step[] = [
        ...(['down', 'click'] as const).flatMap((kind) =>
            (['outside', 'drawer', 'sheet'] as const).map((at) => ({ kind, at })),
        ),
        { kind: 'open-sheet' },
        { kind: 'close-sheet' },
        { kind: 'open-menu' },
    ];
    if (length === 0) {
        yield [];
        return;
    }
    for (const rest of sequences(length - 1)) {
        for (const step of steps) {
            yield [...rest, step];
        }
    }
}

test('the drawer closes only on a press that starts and ends on its own backdrop with no menu open; a sheet closes only itself', () => {
    let runs = 0;
    for (const sequence of [0, 1, 2, 3, 4].flatMap((length) => [...sequences(length)])) {
        const { open, dispatch, close } = world();
        // Spec: the layer whose backdrop took the last press with no menu open, forgotten by any click or any press elsewhere.
        let pressedOn: Layer | null = null;
        for (const step of sequence) {
            if (!open.drawer) {
                break;
            }
            if (step.kind === 'open-sheet') {
                open.sheet = true;
                open.menu = false;
                continue;
            }
            if (step.kind === 'open-menu') {
                open.menu = !open.sheet;
                continue;
            }
            if (step.kind === 'close-sheet') {
                if (open.sheet) {
                    close('sheet');
                    expect(open.drawer, `closing the sheet closed the drawer: ${JSON.stringify(sequence)}`).toBe(true);
                }
                continue;
            }
            const before = { ...open };
            const { top, inside } = dispatch(step.kind, step.at);
            if (step.kind === 'down') {
                pressedOn = inside || (top === 'drawer' && open.menu) ? null : top;
                continue;
            }
            const expected = !inside && pressedOn === top;
            pressedOn = null;
            const label = JSON.stringify(sequence);
            expect(open[top], `${top} after ${label}`).toBe(before[top] && !expected);
            if (top === 'sheet') {
                expect(open.drawer, `a click on the sheet closed the drawer: ${label}`).toBe(true);
            }
        }
        // Leave no press behind for the next sequence.
        closeOnBackdrop.onClick({ target: {}, currentTarget: {} } as never);
        runs++;
    }
    expect(runs).toBe(7381);
});
