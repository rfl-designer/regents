import { useHttp } from '@inertiajs/react';
import { memo } from 'react';

import AgentAvatar, { type AvatarRing } from '@/components/AgentAvatar';
import MessageBody from '@/components/MessageBody';
import type { AgentAuthor, MessagePayload } from '@/types/messages';
import type { RunPayload } from '@/types/runs';

type Props = {
    message: MessagePayload;
    author: AgentAuthor;
    /** The `runs` URL of the `Channel`; "Parar" deletes `<runsUrl>/<run id>`. */
    runsUrl: string;
    onRun: (run: RunPayload) => void;
    onMarkUnread: (messageId: number) => void;
};

const WAITING: Record<NonNullable<RunPayload['wait_reason']>, string> = {
    device_offline: 'Na fila — aguardando o Device',
    agent_busy: 'Na fila — o Agent está ocupado',
    root_busy: 'Na fila — a pasta está em uso',
};

function ringOf(run: RunPayload): AvatarRing {
    if (run.wait_reason === 'device_offline') {
        return 'off';
    }

    if (run.status === 'queued' || run.status === 'running') {
        return run.status;
    }

    return 'idle';
}

function statusLine(run: RunPayload): string | null {
    if (run.status === 'queued') {
        return run.wait_reason ? WAITING[run.wait_reason] : 'Na fila';
    }
    if (run.status === 'running') {
        return run.stopping ? 'Parando…' : 'Em execução';
    }

    return null;
}

function footer(run: RunPayload): string | null {
    const number = new Intl.NumberFormat('pt-BR');

    switch (run.status) {
        case 'completed': {
            const { input, cache_write, cache_read, output } = run.tokens ?? {
                input: 0,
                cache_write: 0,
                cache_read: 0,
                output: 0,
            };

            return `Tokens: ${number.format(input)} de entrada, ${number.format(cache_write)} de cache gravado, ${number.format(cache_read)} de cache lido, ${number.format(output)} de saída`;
        }
        case 'failed':
            return run.error ? `Falhou: ${run.error}` : 'Falhou';
        case 'interrupted':
            return run.cause === 'process_lost'
                ? 'Interrompido: o Device perdeu o processo do Run'
                : 'Interrompido: o Device ficou fora por mais de 10 min';
        case 'stopped':
            return run.started_at === null ? 'Parado na fila' : 'Parado por um Member';
        default:
            return null;
    }
}

/** A `Message` of an `Agent`: the avatar with the ring of its `Run`, the status line and, once it ends, the footer. */
function AgentMessage({ message, author, runsUrl, onRun, onMarkUnread }: Props) {
    const run = message.run;
    const http = useHttp<object, { run: RunPayload }>();
    const status = run && statusLine(run);
    const end = run && footer(run);

    const stop = () => {
        if (run) {
            void http.delete(`${runsUrl}/${run.id}`).then((response) => response && onRun(response.run));
        }
    };

    return (
        <li className="group flex gap-3 rounded-lg px-2 py-1.5">
            <AgentAvatar kit={author.kit} size={32} ring={run ? ringOf(run) : 'idle'} agentId={author.agent_id} />
            <div className="min-w-0 flex-1">
                <p className="text-sm font-semibold">
                    {author.name} <span className="font-normal text-muted">claude</span>
                </p>
                {message.body !== '' && <MessageBody body={message.body} />}
                {status && (
                    <p role="status" className="text-sm text-muted">
                        {status}
                    </p>
                )}
                {end && <p className="text-xs text-muted">{end}</p>}
            </div>
            {run && (run.status === 'queued' || run.status === 'running') && (
                <button
                    type="button"
                    onClick={stop}
                    disabled={http.processing || run.stopping}
                    aria-label={`Parar o Run de ${author.name}`}
                    className="min-h-11 shrink-0 self-start rounded-lg px-3 text-sm text-muted hover:text-ink disabled:opacity-60"
                >
                    Parar
                </button>
            )}
            <button
                type="button"
                onClick={() => onMarkUnread(message.id)}
                className="min-h-11 shrink-0 self-start rounded-lg px-2 text-xs text-muted hover:text-ink pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
            >
                Marcar como não lida
            </button>
        </li>
    );
}

export default memo(AgentMessage);
