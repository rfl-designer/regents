import { useHttp } from '@inertiajs/react';
import { useCallback, useRef } from 'react';

import type { MessageChange } from '@/types/messages';

/** Edits and deletes the `Message`s of the conversation whose `messages` URL is `url`. `onChange` gets the answer. */
export function useMessageChange(url: string, onChange: (change: MessageChange) => void) {
    const http = useHttp<{ body?: string }, { message: MessageChange }>();
    const latest = useRef({ http, onChange });
    latest.current = { http, onChange };

    /** `true` when the server took the new text. */
    const edit = useCallback(
        (messageId: number, body: string) => {
            latest.current.http.transform(() => ({ body }));

            return latest.current.http.patch(`${url}/${messageId}`).then(
                (response) => {
                    if (response) {
                        latest.current.onChange(response.message);
                    }

                    return !!response;
                },
                () => false,
            );
        },
        [url],
    );

    const remove = useCallback(
        (messageId: number) => {
            if (!window.confirm('Apagar esta mensagem? Não dá para desfazer.')) {
                return;
            }
            void latest.current.http.delete(`${url}/${messageId}`).then(
                (response) => response && latest.current.onChange(response.message),
                () => undefined,
            );
        },
        [url],
    );

    return { edit, remove };
}
