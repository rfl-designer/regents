import { router, usePage } from '@inertiajs/react';

import { queryParam, withQuery } from '@/lib/query';

// A `router.reload` that left before a change comes back with the URL of its request, which would undo the change: the old
// URL reads as the new one until the next visit.
const left = new Set<string>();
let current = '';
router.on('start', ({ detail: { visit } }) => {
    if (!visit.async) {
        left.clear();
    }
});
router.on('beforeUpdate', ({ detail: { page } }) => {
    if (left.has(page.url)) {
        page.url = current;
    }
});

/** The view of a page (its tab, filter and page number) kept in its URL, so "Voltar" and a reload come back to it. A change
 * replaces the URL and asks the server for nothing. */
export function useQuery() {
    const { url } = usePage();

    return {
        param: (name: string) => queryParam(url, name),
        setParams: (changes: Record<string, string | null>) => {
            current = withQuery(url, changes);
            left.add(url);
            left.delete(current);
            router.replace({ url: current, preserveState: true, preserveScroll: true });
        },
    };
}
