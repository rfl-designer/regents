/** The last searches of the viewer, per `Workspace`, in this browser only: a convenience, never shared. */
const KEEP = 5;

const key = (workspaceId: number) => `regents.recent-searches.${workspaceId}`;

/** `list` with `query` first, once, and at most five. */
export function withRecent(list: string[], query: string): string[] {
    const text = query.trim();

    return text ? [text, ...list.filter((item) => item !== text)].slice(0, KEEP) : list;
}

export function recentSearches(workspaceId: number): string[] {
    try {
        const stored: unknown = JSON.parse(localStorage.getItem(key(workspaceId)) ?? '[]');

        return Array.isArray(stored) ? stored.filter((item) => typeof item === 'string').slice(0, KEEP) : [];
    } catch {
        return [];
    }
}

export function rememberSearch(workspaceId: number, query: string): void {
    try {
        localStorage.setItem(key(workspaceId), JSON.stringify(withRecent(recentSearches(workspaceId), query)));
    } catch {
        // Without storage the list stays empty.
    }
}

export function forgetSearches(workspaceId: number): void {
    try {
        localStorage.removeItem(key(workspaceId));
    } catch {
        // Nothing was kept.
    }
}
