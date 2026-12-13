import { Link, router } from '@inertiajs/react';
import { Fragment, useEffect, useState } from 'react';

import { joinRoot, RootPicker, splitRoot } from '@/components/AgentFormParts';
import { CheckIcon } from '@/components/Icons';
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
export default function ChannelRoots({
    url,
    devicesUrl,
    rows,
}: {
    url: string;
    devicesUrl: string;
    rows: ChannelRootRow[];
}) {
    const { t } = useI18n();
    // Lives here: a saved row remounts with its new folder, and the confirmation must outlive it.
    const [saved, setSaved] = useState<number | null>(null);

    useEffect(() => {
        if (saved === null) return;
        const timer = setTimeout(() => setSaved(null), 2500);
        return () => clearTimeout(timer);
    }, [saved]);

    return (
        <div
            id="channel-roots"
            popover="auto"
            aria-label={t('channel.roots')}
            className="inset-auto top-14 right-2 m-0 max-h-[calc(100dvh-4.5rem)] [@media(max-height:30rem)]:top-2 [@media(max-height:30rem)]:max-h-[calc(100dvh-1rem)] w-[min(24rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-0 text-ink shadow-lg"
        >
            <h2 className="sticky top-0 z-10 bg-panel px-4 pt-3 pb-2 text-base font-semibold">{t('channel.roots')}</h2>
            <p className="px-4 pb-3 text-sm text-muted">{t('channel_roots.intro')}</p>
            {rows.length === 0 && (
                <p className="px-4 py-2 text-sm text-muted">
                    {t('channel_roots.empty')}{' '}
                    <Link href={devicesUrl} className="text-ink underline underline-offset-2">
                        {t('shell.my_devices')}
                    </Link>
                    .
                </p>
            )}
            {rows.map((row) => (
                <RootRow
                    key={`${row.device_id}:${row.root}`}
                    url={`${url}/roots/${row.device_id}`}
                    row={row}
                    saved={saved === row.device_id}
                    onSaved={() => setSaved(row.device_id)}
                />
            ))}
            <p className="border-t border-line px-4 pt-2 pb-3 text-xs text-muted">{t('channel_roots.worktree_note')}</p>
        </div>
    );
}

function RootRow({
    url,
    row,
    saved,
    onSaved,
}: {
    url: string;
    row: ChannelRootRow;
    saved: boolean;
    onSaved: () => void;
}) {
    const { t } = useI18n();
    const start = row.root !== null && !row.outside ? splitRoot(row.root, row.folders) : null;
    const [folder, setFolder] = useState(start?.folder ?? (row.outside ? '' : (row.folders[0] ?? '')));
    const [subfolder, setSubfolder] = useState(start?.subfolder ?? '');
    const [error, setError] = useState<string>();
    const [busy, setBusy] = useState(false);
    const visit = {
        preserveScroll: true,
        onStart: () => {
            setBusy(true);
            setError(undefined);
        },
        onFinish: () => setBusy(false),
        onSuccess: onSaved,
        onError: (errors: Record<string, string>) => setError(errors.folder),
    };

    return (
        <section className="flex flex-col gap-3 border-t border-line px-4 pt-3">
            <h3 className="text-sm font-semibold">{row.device_name}</h3>
            <div className="flex flex-col gap-0.5">
                <span className="text-xs text-muted">
                    {t(row.outside ? 'channel_roots.saved_unused' : 'channel_roots.current')}
                </span>
                <span className={`text-xs ${row.root === null ? 'text-muted' : 'font-mono'}`}>
                    {row.root === null ? t('channel_roots.default') : <BreakablePath path={row.root} />}
                </span>
            </div>
            {row.outside && (
                <p className="rounded-lg border border-[var(--warn-border)] bg-[var(--warn-bg)] px-3 py-1.5 text-xs text-[var(--warn-fg)] first-letter:uppercase">
                    {t('channel_roots.outside')}
                </p>
            )}
            {!row.outside &&
                row.agents_outside.map((name) => (
                    <p key={name} className="text-xs text-muted">
                        {t('channel_roots.agent_outside', { name })}
                    </p>
                ))}
            <RootPicker
                legend={t('channel_roots.new_folder')}
                folders={row.folders}
                folder={folder}
                subfolder={subfolder}
                onFolder={(value) => {
                    setFolder(value);
                    setError(undefined);
                }}
                onSubfolder={(value) => {
                    setSubfolder(value);
                    setError(undefined);
                }}
                error={error}
            />
            <div className="sticky bottom-0 -mx-4 flex items-center justify-end gap-2 bg-panel px-4 py-2 shadow-[0_-10px_10px_-10px_rgb(0_0_0/0.18)]">
                {saved && (
                    <span role="status" className="mr-auto flex items-center gap-1.5 text-sm font-medium text-ink">
                        <span className="text-accent">
                            <CheckIcon />
                        </span>
                        {t('common.saved')}
                    </span>
                )}
                {row.root !== null && (
                    <button
                        type="button"
                        disabled={busy}
                        onClick={() => router.delete(url, visit)}
                        className="min-h-11 rounded-lg px-3 text-sm text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink disabled:opacity-60"
                    >
                        {t('channel_roots.clear')}
                    </button>
                )}
                <button
                    type="button"
                    disabled={folder === '' || busy || joinRoot(folder, subfolder) === row.root}
                    aria-busy={busy}
                    onClick={() => router.put(url, { folder: joinRoot(folder, subfolder) }, visit)}
                    className="min-h-11 rounded-lg bg-accent px-4 text-sm font-medium text-on-accent transition-colors duration-200 ease-ui hover:bg-accent/85 disabled:opacity-60 aria-busy:animate-pulse"
                >
                    {t('common.save')}
                </button>
            </div>
        </section>
    );
}

/** A path that breaks only after a slash, never inside a folder name (not even at its hyphens). */
function BreakablePath({ path }: { path: string }) {
    // shortcut: a folder name longer than the popover is cut with an ellipsis (the copied text stays whole), fine for real paths.
    return path.split('/').map((part, index) => (
        <Fragment key={index}>
            {index > 0 && (
                <>
                    /<wbr />
                </>
            )}
            <span className="inline-block max-w-full truncate align-bottom">{part}</span>
        </Fragment>
    ));
}
