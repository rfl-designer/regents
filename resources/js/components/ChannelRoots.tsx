import { router } from '@inertiajs/react';
import { Fragment, useState } from 'react';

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
            className="inset-auto top-14 right-2 m-0 max-h-[calc(100dvh-4.5rem)] w-[min(24rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-0 text-ink shadow-lg"
        >
            <h2 className="sticky top-0 z-10 bg-panel px-4 pt-3 pb-2 text-base font-semibold">{t('channel.roots')}</h2>
            {rows.length === 0 && <p className="px-4 py-2 text-sm text-muted">{t('channel_roots.empty')}</p>}
            {rows.map((row) => (
                <RootRow key={`${row.device_id}:${row.root}`} url={`${url}/roots/${row.device_id}`} row={row} />
            ))}
            <p className="border-t border-line px-4 pt-2 pb-3 text-xs text-muted">{t('channel_roots.worktree_note')}</p>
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
        <section className="flex flex-col gap-3 border-t border-line px-4 pt-3">
            <h3 className="text-sm font-semibold">{row.device_name}</h3>
            <div className="flex flex-col gap-0.5">
                <span className="text-xs text-muted">{t('channel_roots.current')}</span>
                <span className={`text-xs ${row.root === null ? 'text-muted' : 'font-mono [overflow-wrap:anywhere]'}`}>
                    {row.root === null ? t('channel_roots.default') : <BreakablePath path={row.root} />}
                </span>
            </div>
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
            <div className="sticky bottom-0 -mx-4 flex justify-end gap-2 bg-panel px-4 py-2">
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
        </section>
    );
}

/** A path that breaks only after a slash, never inside a folder name. */
function BreakablePath({ path }: { path: string }) {
    return path.split('/').map((part, index) => (
        <Fragment key={index}>
            {index > 0 && (
                <>
                    /<wbr />
                </>
            )}
            {part}
        </Fragment>
    ));
}
