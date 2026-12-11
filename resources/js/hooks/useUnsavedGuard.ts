import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { translate, useI18n } from '@/lib/i18n';

/** While `dirty`, leaving the page (a link, the back button, closing the tab) asks first. `onLeave`: the person
 * chose to leave and lose the text. */
export function useUnsavedGuard(dirty: boolean, onLeave?: () => void) {
    const { locale } = useI18n();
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
            if (window.confirm(translate(locale, 'unsaved.leave'))) {
                onLeave?.();
            } else {
                event.preventDefault();
            }
        });

        return () => {
            window.removeEventListener('beforeunload', warn);
            leave();
        };
        // `onLeave` is a new function each render; the listener only needs the last one when it fires.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [dirty, locale]);
}

const DRAFTS = ['wiki-draft:', 'memory-draft:', 'instructions-draft:'];

/** Drops every draft kept in this tab, so the next person to sign in here does not get it. */
export function forgetDrafts() {
    try {
        Object.keys(sessionStorage)
            .filter((key) => DRAFTS.some((prefix) => key.startsWith(prefix)))
            .forEach((key) => sessionStorage.removeItem(key));
    } catch {
        // No storage, no drafts.
    }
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
