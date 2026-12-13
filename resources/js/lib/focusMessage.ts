/** Shows a `Message` of the page in the middle of its list and lights it for a moment; `false` when it is not in the page. */
export function focusMessage(id: number | string): boolean {
    const element = document.getElementById(`message-${id}`);
    if (!element) {
        return false;
    }
    element.scrollIntoView({ block: 'center' });
    element.dataset.focused = 'true';
    // "fading" gives the light a slow exit, apart from the fast hover of the row.
    window.setTimeout(() => {
        element.dataset.focused = 'fading';
        window.setTimeout(() => delete element.dataset.focused, 500);
    }, 3000);

    return true;
}
