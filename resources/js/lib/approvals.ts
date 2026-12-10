/** Shown in the card from this many minutes before the request expires. */
export const URGENT_MINUTES = 10;

/** The Raiz as the owner reads it: the home folder is `~`, a deep path keeps its last two segments. */
export function shortRoot(root: string): string {
    const path = root.replace(/\/+$/, '');
    const home = path.match(/^\/(?:Users|home)\/[^/]+(\/.*)?$/);
    if (home) {
        return `~${home[1] ?? ''}`;
    }
    const segments = path.split('/').filter(Boolean);

    return segments.length > 3 ? `…/${segments.slice(-2).join('/')}` : path;
}

export function shortHost(host: string): string {
    return host.replace(/\.local$/, '');
}

/** The reason of the CLI, unless it is the generic line every command gets. */
export function specificReason(reason: string | null): string | null {
    const text = reason?.trim() ?? '';

    return text === '' || /^this command requires approval\.?$/i.test(text) ? null : text;
}

/** "29 min" while a minute or more is left, "45 s" after that. */
export function expiresIn(seconds: number): string {
    return seconds < 60 ? `${seconds} s` : `${Math.ceil(seconds / 60)} min`;
}
