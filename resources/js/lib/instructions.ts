/** The size the server measures: the UTF-8 bytes of the text without its edges. */
export function instructionsBytes(text: string): number {
    return new TextEncoder().encode(text.trim()).length;
}
