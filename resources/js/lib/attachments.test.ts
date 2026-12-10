import { expect, test } from 'vite-plus/test';

import {
    extensionLabel,
    formatSize,
    isPreviewable,
    MAX_FILE_BYTES,
    MAX_FILES,
    namePasted,
    planUploads,
    previewSize,
} from '@/lib/attachments';

const file = (name: string, size: number) => ({ name, size });

test('the size reads in the largest unit that keeps it above 1', () => {
    expect(formatSize(0)).toBe('0 B');
    expect(formatSize(900)).toBe('900 B');
    expect(formatSize(1536)).toBe('1,5 KB');
    expect(formatSize(25 * 1024 * 1024)).toBe('25 MB');
    expect(formatSize(3.25 * 1024 * 1024)).toBe('3,3 MB');
});

test('only png, jpeg, gif and webp show a preview; svg is a download', () => {
    for (const type of ['image/png', 'image/jpeg', 'image/gif', 'image/webp']) {
        expect(isPreviewable(type)).toBe(true);
    }
    for (const type of ['image/svg+xml', 'application/pdf', 'text/html', '']) {
        expect(isPreviewable(type)).toBe(false);
    }
});

test('a file over 25 MB is refused with its own error and the others go on', () => {
    const plan = planUploads(
        0,
        [file('a.png', 10), file('big.zip', MAX_FILE_BYTES + 1), file('b.txt', MAX_FILE_BYTES)],
        'Maior que 25 MB.',
    );

    expect(plan.accepted.map((item) => item.name)).toEqual(['a.png', 'b.txt']);
    expect(plan.refused).toEqual([{ name: 'big.zip', size: MAX_FILE_BYTES + 1, error: 'Maior que 25 MB.' }]);
    expect(plan.over).toBe(0);
});

test('a Message takes at most 10 files: the surplus is counted, not uploaded', () => {
    const files = Array.from({ length: 5 }, (_, index) => file(`${index}.txt`, 1));
    const plan = planUploads(MAX_FILES - 2, files, 'Maior que 25 MB.');

    expect(plan.accepted.map((item) => item.name)).toEqual(['0.txt', '1.txt']);
    expect(plan.over).toBe(3);
});

test('the preview keeps the proportion and never grows past the box', () => {
    expect(previewSize(1000, 500)).toEqual({ width: 360, height: 180 });
    expect(previewSize(100, 50)).toEqual({ width: 100, height: 50 });
    expect(previewSize(500, 1000)).toEqual({ width: 140, height: 280 });
    expect(previewSize(null, null)).toBeNull();
});

test('the icon label is the extension, short and upper case', () => {
    expect(extensionLabel('relatorio.final.pdf')).toBe('PDF');
    expect(extensionLabel('Makefile')).toBe('');
    expect(extensionLabel('a.tar.gzipped')).toBe('GZIP');
});

test('the size uses the decimal mark of the language', () => {
    expect(formatSize(1536, 'en')).toBe('1.5 KB');
});

test('a pasted screenshot takes the moment it was pasted as its name; a named file keeps its own', () => {
    const at = new Date(2026, 11, 10, 9, 5, 7);
    const png = new File(['x'], 'image.png', { type: 'image/png' });

    expect(namePasted(png, at).name).toBe('print-2026-12-10-090507.png');
    expect(namePasted(png, at, 1).name).toBe('print-2026-12-10-090507-2.png');
    expect(namePasted(png, at).type).toBe('image/png');
    expect(namePasted(new File(['x'], 'checkout.png'), at).name).toBe('checkout.png');
});
