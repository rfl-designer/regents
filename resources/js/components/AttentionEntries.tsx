import { Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { type Key, type Params, useI18n } from '@/lib/i18n';
import { pushState, type PushState } from '@/lib/push';
import type { AttentionItem } from '@/types/shell';

const BOX =
    'flex min-h-11 w-full flex-col justify-center rounded-lg border border-(--warn-border) bg-(--warn-bg) px-3 py-1.5 text-left leading-tight hover:bg-canvas';

const ENDED = {
    failed: 'attention.run_failed',
    interrupted: 'attention.run_interrupted',
    stopped: 'attention.run_stopped',
} as const;

/** One entry of "Atenção imediata" that is not an `ApprovalRequest` or a waiting `Task`. */
export function AttentionEntry({ entry, onOpen }: { entry: AttentionItem; onOpen: () => void }) {
    const { t } = useI18n();
    const [title, detail, url] = describe(entry, t);

    return (
        <Link href={url} onClick={onOpen} className={BOX}>
            <span className="truncate text-sm text-ink">{title}</span>
            <span className="truncate text-xs text-muted">{detail}</span>
        </Link>
    );
}

function describe(entry: AttentionItem, t: (key: Key, params?: Params) => string): [string, string, string] {
    switch (entry.kind) {
        case 'mention':
            return [t('attention.mentions', { count: entry.count }), entry.label, entry.url];
        case 'direct':
            return [t('attention.unread_direct', { count: entry.count }), entry.label, entry.url];
        case 'run_end':
            return [
                t(ENDED[entry.status as keyof typeof ENDED] ?? 'attention.run_ended', { agent: entry.agent }),
                entry.label,
                entry.url,
            ];
        case 'budget':
            return [
                entry.exhausted
                    ? t('attention.budget_exhausted', { name: entry.name })
                    : t('attention.budget_percent', { name: entry.name, percent: entry.percent }),
                t('attention.budget_detail', {
                    used: entry.used,
                    limit: entry.limit,
                    when: entry.resets_when,
                }),
                entry.url,
            ];
    }
}

/**
 * The fixed notice for the owner of a `Device` with no browser that takes push. On an iPhone outside the app of the
 * Home Screen the next step is installing it, so the text says that.
 */
export function EnableNotifications({ href, onOpen }: { href: string; onOpen: () => void }) {
    const { t } = useI18n();
    const [state, setState] = useState<PushState>('ready');
    useEffect(() => setState(pushState()), []);
    const install = state === 'needs-install';

    return (
        <Link
            href={href}
            onClick={onOpen}
            className="flex min-h-11 w-full flex-col justify-center rounded-lg border border-line bg-canvas px-3 py-1.5 text-left leading-tight hover:border-accent"
        >
            <span className="truncate text-sm text-ink">
                {install ? t('attention.install') : t('attention.enable')}
            </span>
            <span className="text-xs text-muted">
                {install ? t('attention.install_hint') : t('attention.enable_hint')}
            </span>
        </Link>
    );
}
