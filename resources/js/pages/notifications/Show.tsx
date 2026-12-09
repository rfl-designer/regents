import { Head, useForm, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import DoNotDisturbSettings, { type Manual, type Schedule } from '@/components/DoNotDisturbSettings';
import NotificationBrowsers, { type BrowserItem } from '@/components/NotificationBrowsers';
import ShellLayout, { useShowChannelList } from '@/layouts/ShellLayout';
import type { Shell } from '@/types/shell';

type Props = {
    settings: { timezone: string; hide_preview: boolean; manual: Manual; schedule: Schedule };
    subscriptions: BrowserItem[];
};

const field =
    'min-h-11 min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

function zones(current: string): string[] {
    const known = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [];

    return known.includes(current) ? known : [current, ...known];
}

export default function Show({ settings, subscriptions }: Props) {
    const { errors } = usePage<{ shell: Shell; errors: Record<string, string> }>().props;
    const showChannelList = useShowChannelList();
    const form = useForm({ timezone: settings.timezone, hide_preview: settings.hide_preview });

    return (
        <>
            <Head title="Notificações" />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">Notificações</h1>
            </header>
            <div className="flex flex-col gap-4 overflow-y-auto p-4">
                <p className="max-w-2xl text-sm text-muted">
                    Estas escolhas são suas e valem para todos os seus Workspaces.
                </p>
                <div className="flex max-w-2xl flex-col gap-4">
                    <NotificationBrowsers browsers={subscriptions} />
                    <DoNotDisturbSettings
                        manual={settings.manual}
                        schedule={settings.schedule}
                        timezone={settings.timezone}
                    />
                    <form
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.put('/notification-settings', { preserveScroll: true });
                        }}
                        aria-labelledby="privacy-title"
                        className="flex flex-col gap-4 rounded-xl border border-line bg-panel p-4"
                    >
                        <h2 id="privacy-title" className="font-display text-base font-semibold">
                            Fuso e privacidade
                        </h2>
                        <label className="flex flex-col gap-1 text-sm text-muted">
                            Fuso do horário diário
                            <select
                                value={form.data.timezone}
                                onChange={(event) => form.setData('timezone', event.target.value)}
                                className={field}
                            >
                                {zones(settings.timezone).map((zone) => (
                                    <option key={zone} value={zone}>
                                        {zone}
                                    </option>
                                ))}
                            </select>
                        </label>
                        {(form.errors.timezone ?? errors.timezone) && (
                            <p role="alert" className="text-sm text-danger">
                                {form.errors.timezone ?? errors.timezone}
                            </p>
                        )}
                        <label className="flex min-h-11 items-start gap-3 text-sm">
                            <input
                                type="checkbox"
                                checked={form.data.hide_preview}
                                onChange={(event) => form.setData('hide_preview', event.target.checked)}
                                className="mt-0.5 size-5 shrink-0 accent-accent"
                            />
                            <span>
                                Ocultar prévia
                                <span className="block text-muted">
                                    A notificação diz só que há um pedido ou uma mensagem, sem comando, canal ou texto.
                                </span>
                            </span>
                        </label>
                        <button
                            type="submit"
                            disabled={form.processing || !form.isDirty}
                            className="flex min-h-11 items-center self-start rounded-lg bg-accent px-4 text-sm font-medium text-on-accent disabled:opacity-60"
                        >
                            Salvar
                        </button>
                    </form>
                </div>
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
