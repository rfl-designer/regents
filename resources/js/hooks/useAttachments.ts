import { http } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';

import { MAX_FILES, planUploads } from '@/lib/attachments';

/** A file of the `Composer`: uploading (`id` null, no `error`), ready (`id` set) or refused (`error` set). */
export type Upload = {
    key: string;
    name: string;
    size: number;
    progress: number;
    id: number | null;
    error: string | null;
};

/** The files a `Message` is about to take. Each goes up as soon as it is added, on its own. Everything resets when `scope` changes. */
export function useAttachments(url: string | null, scope: string) {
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
        setUploads([]);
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
                            patch(key, { error: failure(error.response?.status) });
                        }
                    },
                )
                .finally(() => running.current.delete(key));
        },
        [url, patch],
    );

    const add = useCallback(
        (files: File[]) => {
            const held = uploads.filter((item) => item.error === null).length;
            const plan = planUploads(held, files);
            const entries = plan.accepted.map((file) => ({ file, key: crypto.randomUUID() }));
            setNotice(plan.over > 0 ? `Uma Message leva no máximo ${MAX_FILES} arquivos.` : null);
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
                })),
            ]);
            entries.forEach(({ file, key }) => send(key, file));
        },
        [uploads, send],
    );

    const remove = useCallback((key: string) => {
        running.current.get(key)?.abort();
        running.current.delete(key);
        setNotice(null);
        setUploads((current) => current.filter((item) => item.key !== key));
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

function failure(status: number | undefined): string {
    if (status === 413 || status === 422) {
        return 'Maior que 25 MB.';
    }

    return status === undefined ? 'Falha de rede. Remova e tente de novo.' : 'Não foi possível enviar.';
}
