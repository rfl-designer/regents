/** One query parameter of an Inertia `page.url`. After a reload that URL keeps the `#hash`, which is not part of the query. */
export function queryParam(url: string, name: string): string | null {
    return new URL(url, 'http://regents.invalid').searchParams.get(name);
}

/** The same URL with these query parameters, where `null` takes one out. The `#hash` goes away: it named a place of the old view. */
export function withQuery(url: string, changes: Record<string, string | null>): string {
    const next = new URL(url, 'http://regents.invalid');
    for (const [name, value] of Object.entries(changes)) {
        if (value === null) {
            next.searchParams.delete(name);
        } else {
            next.searchParams.set(name, value);
        }
    }

    return `${next.pathname}${next.search}`;
}
