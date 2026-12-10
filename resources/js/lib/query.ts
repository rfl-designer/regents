/** One query parameter of an Inertia `page.url`. After a reload that URL keeps the `#hash`, which is not part of the query. */
export function queryParam(url: string, name: string): string | null {
    return new URL(url, 'http://regents.invalid').searchParams.get(name);
}
