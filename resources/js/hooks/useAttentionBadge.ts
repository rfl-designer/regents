import { useEffect, useRef } from 'react';

import { badgeTitle, setAppBadge } from '@/lib/badges';

/**
 * The tab title and the app badge carry `total`, the same number the list and the `Workspace` dots add up to. At zero
 * the page's own title comes back. A page that sets its title again (Inertia's `Head`) gets the count put back.
 */
export function useAttentionBadge(total: number) {
    const own = useRef<string | null>(null);

    useEffect(() => {
        const wanted = total > 0 ? badgeTitle(total) : null;
        const apply = () => {
            if (document.title !== (wanted ?? '') && !/^\(\d+\) Regents$/.test(document.title)) {
                own.current = document.title;
            }
            if (wanted !== null && document.title !== wanted) {
                document.title = wanted;
            } else if (wanted === null && own.current !== null && /^\(\d+\) Regents$/.test(document.title)) {
                document.title = own.current;
            }
        };
        apply();
        const observer = new MutationObserver(apply);
        observer.observe(document.head, { childList: true, subtree: true, characterData: true });
        setAppBadge(total);

        return () => observer.disconnect();
    }, [total]);
}
