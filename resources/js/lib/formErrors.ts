// On a short screen the error renders below the fold, and a plain focus scrolls only far enough to show the field.
export function focusFirstInvalid(errors: Record<string, string>): void {
    const [field] = Object.keys(errors);
    const element = field ? document.querySelector<HTMLInputElement>(`[name="${CSS.escape(field)}"]`) : null;
    element?.focus({ preventScroll: true });
    element?.scrollIntoView({ block: 'center' });
    // The alert renders after this callback, and the retry button below it must stay in reach too: wait one more frame for its layout.
    requestAnimationFrame(() =>
        requestAnimationFrame(() => {
            element?.form?.querySelector('[role="alert"]')?.scrollIntoView({ block: 'nearest' });
            element?.form?.querySelector('button[type="submit"]')?.scrollIntoView({ block: 'nearest' });
        }),
    );
}
