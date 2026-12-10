import { expect, test } from 'vite-plus/test';

import { expiresIn, shortHost, shortRoot, specificReason } from '@/lib/approvals';

test('a home folder reads as ~', () => {
    expect(shortRoot('/Users/rafael/Projects/regents')).toBe('~/Projects/regents');
    expect(shortRoot('/home/rafael')).toBe('~');
    expect(shortRoot('/Users/rafael/')).toBe('~');
});

test('a deep root keeps its last two segments', () => {
    expect(shortRoot('/private/tmp/claude-501/-Users-x/scratchpad/demo-m10/repo')).toBe('…/demo-m10/repo');
    expect(shortRoot('/srv/app')).toBe('/srv/app');
});

test('the host loses .local', () => {
    expect(shortHost('Rafaels-MacBook-Air.local')).toBe('Rafaels-MacBook-Air');
    expect(shortHost('build-box')).toBe('build-box');
});

test('the generic reason of the CLI is dropped, a specific one stays', () => {
    expect(specificReason('This command requires approval')).toBeNull();
    expect(specificReason('  This command requires approval.  ')).toBeNull();
    expect(specificReason('Git push to a protected branch')).toBe('Git push to a protected branch');
    expect(specificReason(null)).toBeNull();
});

test('the time left reads in minutes, then in seconds', () => {
    expect(expiresIn(1795)).toBe('30 min');
    expect(expiresIn(61)).toBe('2 min');
    expect(expiresIn(59)).toBe('59 s');
    expect(expiresIn(0)).toBe('0 s');
});
