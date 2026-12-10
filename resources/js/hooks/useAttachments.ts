import { http } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';

import { isPreviewable, MAX_FILES, planUploads } from '@/lib/attachments';
import { type Locale, translate, useI18n } from '@/lib/i18n';

/** A file of the `Composer`: uploading (`id` null, no `error`), ready (`id` set) or refused (`error` set). */
export type Upload = {
    key: string;
    name: string;
    size: number;
    progress: number;
    id: number | null;
    error: string | null;
    /** A local thumbnail of an image, until the `Composer` lets it go. */
    preview?: string;
};

/** The files a `Message` is about to take. Each goes up as soon as it is added, on its own. Everything resets when `scope` changes. */
export function useAttachments(url: string | null, scope: string) {
    const { locale } = useI18n();
    const [uploads, setUploads] = useState<Upload[]>([]);
    const [notice, setNotice] = useState<string | null>(null);
    const running = useRef(new Map<string, AbortController>());

    const patch = useCallback(
        (key: string, change: Partial<Upload>) =>
            setUploads((current) => current.map((item) => (item.key === key ? { ...item, ...change } : item))),
        [],
    );

    const reset = useCallback(() => {
        running.current.forEach((controller) => controller.abort());
        running.current.clear();
        setUploads((current) => {
            current.forEach(forgetPreview);
            return [];
        });
        setNotice(null);
    }, []);

    useEffect(() => reset, [scope, reset]);

    const send = useCallback(
        (key: string, file: File) => {
            if (url === null) {
                return;
            }
            const controller = new AbortController();
            running.current.set(key, controller);
            const body = new FormData();
            body.append('file', file);
            http.getClient()
                .request({
                    method: 'post',
                    url,
                    data: body,
                    headers: { Accept: 'application/json' },
                    signal: controller.signal,
                    onUploadProgress: (event) => patch(key, { progress: event.progress ?? 0 }),
                })
                .then(
                    (response) => patch(key, { id: JSON.parse(response.data).attachment.id as number, progress: 1 }),
                    (error: { response?: { status: number } }) => {
                        if (!controller.signal.aborted) {
                            patch(key, { error: failure(locale, error.response?.status) });
                        }
                    },
                )
                .finally(() => running.current.delete(key));
        },
        [url, patch, locale],
    );

    const add = useCallback(
        (files: File[]) => {
            const held = uploads.filter((item) => item.error === null).length;
            const plan = planUploads(held, files, translate(locale, 'composer.too_big'));
            const entries = plan.accepted.map((file) => ({ file, key: crypto.randomUUID() }));
            setNotice(plan.over > 0 ? translate(locale, 'composer.too_many', { max: MAX_FILES }) : null);
            setUploads((current) => [
                ...current,
                ...plan.refused.map((item) => ({ ...item, key: crypto.randomUUID(), progress: 0, id: null })),
                ...entries.map(({ file, key }) => ({
                    key,
                    name: file.name,
                    size: file.size,
                    progress: 0,
                    id: null,
                    error: null,
                    preview: isPreviewable(file.type) ? URL.createObjectURL(file) : undefined,
                })),
            ]);
            entries.forEach(({ file, key }) => send(key, file));
        },
        [uploads, send, locale],
    );

    const remove = useCallback((key: string) => {
        running.current.get(key)?.abort();
        running.current.delete(key);
        setNotice(null);
        setUploads((current) => {
            current.filter((item) => item.key === key).forEach(forgetPreview);
            return current.filter((item) => item.key !== key);
        });
    }, []);

    const ready = uploads.filter((item) => item.id !== null);

    return {
        uploads,
        notice,
        add,
        remove,
        reset,
        ids: ready.map((item) => item.id as number),
        busy: uploads.some((item) => item.id === null && item.error === null),
        enabled: url !== null,
    };
}

function failure(locale: Locale, status: number | undefined): string {
    if (status === 413 || status === 422) {
        return translate(locale, 'composer.too_big');
    }

    return translate(locale, status === undefined ? 'composer.offline' : 'composer.failed');
}

function forgetPreview(upload: Upload) {
    if (upload.preview) {
        URL.revokeObjectURL(upload.preview);
    }
}
