import { expect, test } from 'vite-plus/test';

import { mentionsHandle } from '@/lib/mentions';

test('a handle is mentioned the way the server reads it', () => {
    expect(mentionsHandle('oi @ana-demo, vem', 'ana-demo')).toBe(true);
    expect(mentionsHandle('@Ana-Demo-', 'ana-demo')).toBe(true);
    expect(mentionsHandle('(@ana-demo)', 'ana-demo')).toBe(true);
    expect(mentionsHandle('email@ana-demo', 'ana-demo')).toBe(false);
    expect(mentionsHandle('@ana-demos', 'ana-demo')).toBe(false);
});

test('code does not mention', () => {
    expect(mentionsHandle('use `@ana-demo` assim', 'ana-demo')).toBe(false);
    expect(mentionsHandle('```\n@ana-demo\n```\nfim', 'ana-demo')).toBe(false);
    expect(mentionsHandle('```\n@ana-demo\n```\n@ana-demo', 'ana-demo')).toBe(true);
});
