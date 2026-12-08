import { router } from '@inertiajs/react';
import { useEffect } from 'react';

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
