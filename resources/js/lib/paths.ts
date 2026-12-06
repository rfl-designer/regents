/** `raw` as an absolute path with no `.` or `..` component, no `//` and no trailing `/`; `null` otherwise. */
export function normalizeAbsolute(raw: string): string | null {
    const path = raw.trim();
    if (!path.startsWith('/')) {
        return null;
    }
    const components = path.slice(1);
    if (components === '') {
        return path;
    }

    return components.split('/').every((component) => !['', '.', '..'].includes(component)) ? path : null;
}

/** Whether `path` is `ancestor` or below it, by whole components: `/a/b` contains `/a/b/c`, not `/a/bc`. */
export function contains(ancestor: string, path: string): boolean {
    return ancestor === '/' || path === ancestor || path.startsWith(`${ancestor}/`);
}

export function overlaps(a: string, b: string): boolean {
    return contains(a, b) || contains(b, a);
}
