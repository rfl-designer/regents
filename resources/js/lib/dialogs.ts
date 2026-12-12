import type { MouseEvent, SyntheticEvent } from 'react';

type Box = { left: number; right: number; top: number; bottom: number };

export function isOutside(box: Box, x: number, y: number) {
    return x < box.left || x > box.right || y < box.top || y > box.bottom;
}

/** A click on the backdrop of a modal `<dialog>` lands on the dialog itself, outside its box. */
export function closeOnBackdrop(event: MouseEvent<HTMLDialogElement>) {
    const dialog = event.currentTarget;
    if (event.target === dialog && isOutside(dialog.getBoundingClientRect(), event.clientX, event.clientY)) {
        dialog.close();
    }
}

/** React carries the `close` of a nested `<dialog>` (image viewer, sheet) up its tree: only the dialog's own closes it. */
export function ownClose(onClose: () => void) {
    return (event: SyntheticEvent<HTMLDialogElement>) => {
        if (event.target === event.currentTarget) {
            onClose();
        }
    };
}
