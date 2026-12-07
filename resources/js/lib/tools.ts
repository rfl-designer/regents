/** `mcp__regents__github__create_issue`, or the `github__create_issue` of an approval, reads as "github · create_issue". */
export function toolName(raw: string): string {
    return raw
        .replace(/^mcp__regents__/, '')
        .replace(/^mcp__/, '')
        .replace('__', ' · ');
}
