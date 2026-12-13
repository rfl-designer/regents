import type { MouseEvent, PointerEvent, SyntheticEvent } from 'react';

type Box = { left: number; right: number; top: number; bottom: number };

export function isOutside(box: Box, x: number, y: number) {
    return x < box.left || x > box.right || y < box.top || y > box.bottom;
}

/** A press on the backdrop of a modal `<dialog>` lands on the dialog itself, outside its box. */
function onBackdrop(event: MouseEvent<HTMLDialogElement>) {
    const dialog = event.currentTarget;
    return event.target === dialog && isOutside(dialog.getBoundingClientRect(), event.clientX, event.clientY);
}

let pressed: HTMLDialogElement | null = null;

/**
 * Spread on a modal `<dialog>`: a click on its backdrop closes it. The press must start there too, so a text
 * selection dragged out of a field does not close the dialog. `requestClose()` fires `cancel`, as `Esc` does, so a
 * dialog that guards unsaved text guards this close too.
 */
export const closeOnBackdrop = {
    onPointerDown(event: PointerEvent<HTMLDialogElement>) {
        // The first press outside an open menu only closes the menu (light dismiss), never the dialog under it.
        if (onBackdrop(event) && !event.currentTarget.querySelector(':popover-open')) {
            pressed = event.currentTarget;
        } else if (pressed === event.currentTarget) {
            // A press with no click (pointercancel, a scroll) must not let a later drag-out close.
            pressed = null;
        }
    },
    onClick(event: MouseEvent<HTMLDialogElement>) {
        const dialog = event.currentTarget;
        const close = pressed === dialog && onBackdrop(event);
        pressed = null;
        if (close) {
            if ('requestClose' in dialog) {
                dialog.requestClose();
            } else {
                (dialog as HTMLDialogElement).close();
            }
        }
    },
};

/**
 * Runs `then` when the exit of a closed `<dialog>` and of its backdrop ends: a parent that unmounts the dialog at
 * once would cut it.
 */
export function afterExit(dialog: HTMLDialogElement, then: () => void) {
    const exits =
        typeof dialog.getAnimations === 'function'
            ? dialog
                  .getAnimations({ subtree: true })
                  .filter((animation) => (animation.effect as KeyframeEffect | null)?.target === dialog)
            : [];
    if (exits.length === 0) {
        then();
        return;
    }
    void Promise.allSettled(exits.map((animation) => animation.finished)).then(then);
}

/** React carries the `close` of a nested `<dialog>` (image viewer, sheet) up its tree: only the dialog's own closes it. */
export function ownClose(onClose: () => void) {
    return (event: SyntheticEvent<HTMLDialogElement>) => {
        if (event.target === event.currentTarget) {
            afterExit(event.currentTarget, onClose);
        }
    };
}
