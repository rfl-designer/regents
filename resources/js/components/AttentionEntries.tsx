import { Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { pushState, type PushState } from '@/lib/push';
import type { AttentionItem } from '@/types/shell';

const BOX =
    'flex min-h-11 w-full flex-col justify-center rounded-lg border border-(--warn-border) bg-(--warn-bg) px-3 py-1.5 text-left leading-tight hover:bg-canvas';

const ENDED = {
    failed: 'falhou',
    interrupted: 'foi interrompido',
    stopped: 'parou: Budget esgotado',
} as const;

function plural(count: number, one: string, many: string): string {
    return `${count} ${count === 1 ? one : many}`;
}

/** One entry of "Atenção imediata" that is not an `ApprovalRequest` or a waiting `Task`. */
export function AttentionEntry({ entry, onOpen }: { entry: AttentionItem; onOpen: () => void }) {
    const [title, detail, url] = describe(entry);

    return (
        <Link href={url} onClick={onOpen} className={BOX}>
            <span className="truncate text-sm text-ink">{title}</span>
            <span className="truncate text-xs text-muted">{detail}</span>
        </Link>
    );
}

function describe(entry: AttentionItem): [string, string, string] {
    switch (entry.kind) {
        case 'mention':
            return [plural(entry.count, 'menção', 'menções'), entry.label, entry.url];
        case 'direct':
            return [plural(entry.count, 'mensagem não lida', 'mensagens não lidas'), entry.label, entry.url];
        case 'run_end':
            return [
                `@${entry.agent} ${ENDED[entry.status as keyof typeof ENDED] ?? 'terminou'}`,
                entry.label,
                entry.url,
            ];
        case 'budget':
            return [
                `${entry.name} · Budget ${entry.exhausted ? 'esgotado' : `em ${entry.percent}%`}`,
                `${entry.used.toLocaleString('pt-BR')} / ${entry.limit.toLocaleString('pt-BR')} · volta ${entry.resets_when}`,
                entry.url,
            ];
    }
}

/**
 * The fixed notice for the owner of a `Device` with no browser that takes push. On an iPhone outside the app of the
 * Home Screen the next step is installing it, so the text says that.
 */
export function EnableNotifications({ href, onOpen }: { href: string; onOpen: () => void }) {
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
                {install ? 'Adicionar à Tela de Início' : 'Ativar notificações'}
            </span>
            <span className="truncate text-xs text-muted">
                {install ? 'No iPhone o aviso só chega pelo app' : 'Receba o aviso quando um Agent precisar de você'}
            </span>
        </Link>
    );
}
