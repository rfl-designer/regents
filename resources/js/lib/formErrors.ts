// On a short screen the error renders below the fold, and a plain focus scrolls only far enough to show the field.
export function focusFirstInvalid(errors: Record<string, string>): void {
    const [field] = Object.keys(errors);
    const element = field ? document.querySelector<HTMLInputElement>(`[name="${CSS.escape(field)}"]`) : null;
    element?.focus({ preventScroll: true });
    element?.scrollIntoView({ block: 'center' });
    // The alert renders after this callback, and on the login it sits below the fields.
    requestAnimationFrame(() => element?.form?.querySelector('[role="alert"]')?.scrollIntoView({ block: 'nearest' }));
}
