import { expect, test } from 'vite-plus/test';

import { briefError } from '@/lib/runs';

test('the message of the footer is the first line of the error', () => {
    expect(briefError('apiKeyHelper falhou: token vencido\n    at helper.js:3')).toBe(
        'apiKeyHelper falhou: token vencido',
    );
});

test('a long first line is cut at 140 characters, the ellipsis included', () => {
    const cut = briefError('x'.repeat(300));

    expect(cut).toBe(`${'x'.repeat(139)}…`);
    expect(cut?.length).toBe(140);
});

test('an error with no text gives no message', () => {
    expect(briefError(null)).toBeNull();
    expect(briefError('   \n  ')).toBeNull();
});
