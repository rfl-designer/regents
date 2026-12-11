import { beforeEach, expect, test, vi } from 'vite-plus/test';

import { useQuery } from '@/hooks/useQuery';

const inertia = vi.hoisted(() => ({
    url: '',
    listeners: {} as Record<string, (event: { detail: object }) => void>,
}));
vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ url: inertia.url }),
    router: {
        on: (name: string, listener: (event: { detail: object }) => void) => (inertia.listeners[name] = listener),
        replace: ({ url }: { url: string }) => (inertia.url = url),
    },
}));

/** The URL the page keeps when a response that carries `url` arrives. */
function arrive(url: string): string {
    const page = { url };
    inertia.listeners.beforeUpdate({ detail: { page } });

    return page.url;
}

const start = (async: boolean) => inertia.listeners.start({ detail: { visit: { async } } });

beforeEach(() => {
    start(false);
    inertia.url = '/agents/6?tab=runs';
});

test('a reload that left before a filter does not undo it', () => {
    useQuery().setParams({ status: 'failed' });
    start(true);

    expect(arrive('/agents/6?tab=runs')).toBe('/agents/6?tab=runs&status=failed');
});

test('each older URL reads as the last one, and the last one stays', () => {
    useQuery().setParams({ status: 'failed' });
    useQuery().setParams({ page: '2' });

    expect(arrive('/agents/6?tab=runs')).toBe('/agents/6?tab=runs&status=failed&page=2');
    expect(arrive('/agents/6?tab=runs&status=failed')).toBe('/agents/6?tab=runs&status=failed&page=2');
    expect(arrive('/agents/6?tab=runs&status=failed&page=2')).toBe('/agents/6?tab=runs&status=failed&page=2');
});

test('going back to a filter already left keeps it', () => {
    useQuery().setParams({ status: 'failed' });
    useQuery().setParams({ status: null });

    expect(arrive('/agents/6?tab=runs')).toBe('/agents/6?tab=runs');
    expect(arrive('/agents/6?tab=runs&status=failed')).toBe('/agents/6?tab=runs');
});

test('a visit to another page forgets the old URLs', () => {
    useQuery().setParams({ status: 'failed' });
    start(false);

    expect(arrive('/agents/6?tab=runs')).toBe('/agents/6?tab=runs');
});
