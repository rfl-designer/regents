// The whitespace of the server (Rust `trim`): `String.trim` takes U+FEFF too and leaves U+0085.
const EDGES = /^\p{White_Space}+|(?<!\p{White_Space})\p{White_Space}+$/gu;

/** The size the server measures: the UTF-8 bytes of the text without NUL and without its edges. */
export function instructionsBytes(text: string): number {
    return new TextEncoder().encode(text.replaceAll('\0', '').replace(EDGES, '')).length;
}
