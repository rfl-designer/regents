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

/** The `error` the server sends with a refusal, or the fallback when the answer has none. */
export function refusalOf(failure: unknown, fallback: string): string {
    const data = (failure as { response?: { data?: string } }).response?.data;
    try {
        return (JSON.parse(data ?? '') as { error?: string }).error ?? fallback;
    } catch {
        return fallback;
    }
}

/** The name of the `Agent` that a "não rodou: Budget … esgotado" notice is about, in either language; `null` for any
 * other notice. The notice is only text, so its first word names the `Agent`. */
export function budgetNoticeAgent(body: string): string | null {
    return /^@(\S+) (?:não rodou|did not run): .*Budget/.exec(body)?.[1] ?? null;
}
