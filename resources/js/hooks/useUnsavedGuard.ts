import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

/** While `dirty`, leaving the page (a link, the back button, closing the tab) asks first. */
export function useUnsavedGuard(dirty: boolean) {
    useEffect(() => {
        if (!dirty) {
            return;
        }
        const warn = (event: BeforeUnloadEvent) => event.preventDefault();
        window.addEventListener('beforeunload', warn);
        const leave = router.on('before', (event) => {
            const { visit } = event.detail;
            // A partial reload (the event of a write someone else made) keeps this page and the text on it.
            if (visit.method !== 'get' || visit.only.length > 0 || visit.except.length > 0) {
                return;
            }
            if (!window.confirm('Sair sem gravar? O texto que você escreveu se perde.')) {
                event.preventDefault();
            }
        });

        return () => {
            window.removeEventListener('beforeunload', warn);
            leave();
        };
    }, [dirty]);
}

/**
 * Keeps the unsaved text of a form in this tab under `key`, so the back button of the browser, which leaves with no
 * question, loses nothing: the next open of the form gets the text back. Returns whether it did, and `forget`.
 */
export function useDraft<T>(key: string, data: T, dirty: boolean, restore: (draft: T) => void) {
    const [recovered, setRecovered] = useState(false);
    useEffect(() => {
        const saved = readDraft<T>(key);
        if (saved !== null) {
            restore(saved);
            setRecovered(true);
        }
        // Only on open: `restore` changes every render.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [key]);
    useEffect(() => {
        try {
            if (dirty) {
                sessionStorage.setItem(key, JSON.stringify(data));
            } else {
                sessionStorage.removeItem(key);
            }
        } catch {
            // No storage (a private window): the guard still asks on links and reloads.
        }
    }, [key, data, dirty]);
    const forget = () => {
        setRecovered(false);
        try {
            sessionStorage.removeItem(key);
        } catch {
            // Nothing was kept.
        }
    };

    return { recovered, forget };
}

function readDraft<T>(key: string): T | null {
    try {
        const saved = sessionStorage.getItem(key);

        return saved === null ? null : (JSON.parse(saved) as T);
    } catch {
        return null;
    }
}
