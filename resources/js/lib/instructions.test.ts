import { expect, test } from 'vite-plus/test';

import { instructionsBytes } from '@/lib/instructions';

test('the edges do not count', () => {
    expect(instructionsBytes('  \n abc def \n\t ')).toBe(7);
    expect(instructionsBytes(' \n ')).toBe(0);
});

test('the edges are the ones the server cuts', () => {
    expect(instructionsBytes('\u0085a\u0085')).toBe(1);
    expect(instructionsBytes('\uFEFFa')).toBe(4);
    expect(instructionsBytes('a\0b')).toBe(2);
});

test('an accented character counts 2 bytes', () => {
    expect(instructionsBytes('é')).toBe(2);
});
