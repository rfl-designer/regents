import { router } from '@inertiajs/react';
import { useState } from 'react';

import { joinRoot, RootPicker, splitRoot } from '@/components/AgentFormParts';
import { useI18n } from '@/lib/i18n';

export type ChannelRootRow = {
    device_id: number;
    device_name: string;
    /** The folders of the active `DeviceGrant`s of the `Device`. */
    folders: string[];
    root: string | null;
    /** The saved folder is not inside `folders`. */
    outside: boolean;
    /** The `Agent`s of the `Channel` whose `DeviceGrant` does not hold the folder. */
    agents_outside: string[];
};

/** The popover of the folders of a `Channel`: one row per `Device`, with the folder where its `Runs` start. */
export default function ChannelRoots({ url, rows }: { url: string; rows: ChannelRootRow[] }) {
    const { t } = useI18n();

    return (
        <div
            id="channel-roots"
            popover="auto"
            aria-label={t('channel.roots')}
            className="inset-auto top-14 right-2 m-0 max-h-[60dvh] w-[min(22rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
        >
            <h2 className="px-2 pt-1 text-sm font-medium">{t('channel.roots')}</h2>
            {rows.length === 0 && <p className="px-2 py-2 text-sm text-muted">{t('channel_roots.empty')}</p>}
            {rows.map((row) => (
                <RootRow key={`${row.device_id}:${row.root}`} url={`${url}/roots/${row.device_id}`} row={row} />
            ))}
            <p className="px-2 pt-2 text-xs text-muted">{t('channel_roots.worktree_note')}</p>
        </div>
    );
}

function RootRow({ url, row }: { url: string; row: ChannelRootRow }) {
    const { t } = useI18n();
    const start = row.root !== null && !row.outside ? splitRoot(row.root, row.folders) : null;
    const [folder, setFolder] = useState(start?.folder ?? row.folders[0] ?? '');
    const [subfolder, setSubfolder] = useState(start?.subfolder ?? '');
    const [error, setError] = useState<string>();
    const visit = { preserveScroll: true, onError: (errors: Record<string, string>) => setError(errors.folder) };

    return (
        <div className="flex flex-col gap-2 rounded-lg px-2 py-2">
            <span className="text-sm font-medium">{row.device_name}</span>
            <span className="font-mono text-xs break-all text-muted">{row.root ?? t('channel_roots.default')}</span>
            {row.outside && <p className="text-xs text-danger">{t('channel_roots.outside')}</p>}
            {row.agents_outside.map((name) => (
                <p key={name} className="text-xs text-muted">
                    {t('channel_roots.agent_outside', { name })}
                </p>
            ))}
            <RootPicker
                folders={row.folders}
                folder={folder}
                subfolder={subfolder}
                onFolder={setFolder}
                onSubfolder={setSubfolder}
                error={error}
            />
            <div className="flex justify-end gap-2">
                {row.root !== null && (
                    <button
                        type="button"
                        onClick={() => router.delete(url, visit)}
                        className="min-h-11 rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('channel_roots.clear')}
                    </button>
                )}
                <button
                    type="button"
                    disabled={folder === ''}
                    onClick={() => router.put(url, { folder: joinRoot(folder, subfolder) }, visit)}
                    className="min-h-11 rounded-lg bg-accent px-4 text-sm font-medium text-on-accent disabled:opacity-60"
                >
                    {t('common.save')}
                </button>
            </div>
        </div>
    );
}
