import { formatNumber, type Locale } from '@/lib/i18n';

export const MAX_FILE_BYTES = 25 * 1024 * 1024;
export const MAX_FILES = 10;

const PREVIEW_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];

export function formatSize(bytes: number, locale: Locale = 'pt-BR'): string {
    const units = ['B', 'KB', 'MB', 'GB'];
    let value = bytes;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit += 1;
    }

    return `${formatNumber(locale, value, { maximumFractionDigits: 1 })} ${units[unit]}`;
}

/** SVG can carry script: it stays a download card. */
export function isPreviewable(contentType: string): boolean {
    return PREVIEW_TYPES.includes(contentType);
}

type Sized = { name: string; size: number };

/**
 * Splits what the person chose: what goes up, what is too big (each with its own error), and how many
 * files did not fit in the 10 of a `Message`. `taken` is how many files the `Composer` already holds.
 */
export function planUploads<T extends Sized>(taken: number, files: T[], tooBig = 'Maior que 25 MB.') {
    const refused: (Sized & { error: string })[] = [];
    const accepted: T[] = [];
    let over = 0;
    for (const file of files) {
        if (file.size > MAX_FILE_BYTES) {
            refused.push({ name: file.name, size: file.size, error: tooBig });
        } else if (taken + accepted.length < MAX_FILES) {
            accepted.push(file);
        } else {
            over += 1;
        }
    }

    return { accepted, refused, over };
}

/** The inline box of an image: its proportion, inside 360 x 280. `null` when the server did not read the size. */
export function previewSize(width: number | null, height: number | null) {
    if (!width || !height) {
        return null;
    }
    const scale = Math.min(360 / width, 280 / height, 1);

    return { width: Math.round(width * scale), height: Math.round(height * scale) };
}

export function extensionLabel(name: string): string {
    const dot = name.lastIndexOf('.');

    return dot < 0 ? '' : name.slice(dot + 1, dot + 5).toUpperCase();
}
