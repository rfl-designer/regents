const BRIEF = 140;

/** The first line of an error, cut at 140 characters. The footer of a `Message` shows it; the panel shows the whole error. */
export function briefError(error: string | null, limit = BRIEF): string | null {
    const line = error
        ?.split('\n')
        .map((text) => text.trim())
        .find((text) => text !== '');
    if (line === undefined) {
        return null;
    }

    const chars = Array.from(line);

    return chars.length > limit ? `${chars.slice(0, limit - 1).join('')}…` : line;
}
