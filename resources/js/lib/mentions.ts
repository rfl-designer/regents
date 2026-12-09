/** Whether `body` mentions `handle`, as the server reads it: `@handle` outside inline code and fenced blocks. */
export function mentionsHandle(body: string, handle: string): boolean {
    if (!body.includes('@')) {
        return false;
    }
    let fence: string | null = null;

    for (const line of body.split('\n')) {
        const marker = line.startsWith('```') ? '```' : line.startsWith('~~~') ? '~~~' : null;
        if (fence !== null) {
            fence = marker === fence ? null : fence;
            continue;
        }
        if (marker !== null) {
            fence = marker;
            continue;
        }
        const pieces = line.split('`');
        const outside = pieces.filter((_, index) => index % 2 === 0 || index === pieces.length - 1);
        for (const piece of outside) {
            for (const found of piece.matchAll(/(^|[^\p{L}\p{N}-])@([A-Za-z0-9-]+)/gu)) {
                if (found[2].replace(/-+$/, '').toLowerCase() === handle) {
                    return true;
                }
            }
        }
    }

    return false;
}
