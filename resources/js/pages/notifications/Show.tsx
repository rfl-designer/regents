import { Head, useForm, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { PasswordCard, type Tailscale, TailscaleCard, type Totp, TotpCard } from '@/components/AccountAccess';
import DoNotDisturbSettings, { type Manual, type Schedule } from '@/components/DoNotDisturbSettings';
import NotificationBrowsers, { type BrowserItem } from '@/components/NotificationBrowsers';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { type Locale, useI18n } from '@/lib/i18n';

type Props = {
    settings: {
        timezone: string;
        locale: Locale;
        hide_preview: boolean;
        manual: Manual;
        schedule: Schedule;
        schedule_until: string | null;
    };
    subscriptions: BrowserItem[];
    tailscale: Tailscale;
    totp: Totp;
};

const field =
    'min-h-11 min-w-0 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

function zones(current: string): string[] {
    const known = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [];

    return known.includes(current) ? known : [current, ...known];
}

export default function Show({ settings, subscriptions, tailscale, totp }: Props) {
    const { errors } = usePage<{ errors: Record<string, string> }>().props;
    const { t } = useI18n();
    const form = useForm({
        timezone: settings.timezone,
        hide_preview: settings.hide_preview,
        locale: settings.locale,
    });

    return (
        <>
            <Head title={t('account.title')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{t('account.title')}</h1>
            </header>
            <div className="relative overflow-y-auto p-4">
                <div className="mx-auto flex w-full max-w-2xl flex-col gap-4 compact:max-w-none">
                    <p className="text-sm text-muted">{t('account.intro')}</p>
                    <NotificationBrowsers browsers={subscriptions} />
                    <DoNotDisturbSettings
                        manual={settings.manual}
                        schedule={settings.schedule}
                        timezone={settings.timezone}
                        scheduleUntil={settings.schedule_until}
                    />
                    <form
                        onSubmit={(event) => {
                            event.preventDefault();
                            form.put('/notification-settings', {
                                preserveScroll: true,
                                // The stream and the document read the language once: a new one starts them again.
                                onSuccess: () => form.data.locale !== settings.locale && window.location.reload(),
                            });
                        }}
                        aria-labelledby="privacy-title"
                        className="flex flex-col gap-4 rounded-xl border border-line bg-panel p-4"
                    >
                        <h2 id="privacy-title" className="font-display text-base font-semibold">
                            {t('account.preferences')}
                        </h2>
                        <label className="flex flex-col gap-1 text-sm text-muted">
                            {t('account.language')}
                            <select
                                value={form.data.locale}
                                onChange={(event) => form.setData('locale', event.target.value as Locale)}
                                className={field}
                            >
                                <option value="pt-BR">{t('account.language_pt')}</option>
                                <option value="en">{t('account.language_en')}</option>
                            </select>
                            <span>{t('account.language_hint')}</span>
                        </label>
                        {(form.errors.locale ?? errors.locale) && (
                            <p role="alert" className="text-sm text-danger">
                                {form.errors.locale ?? errors.locale}
                            </p>
                        )}
                        <label className="flex flex-col gap-1 text-sm text-muted">
                            {t('account.timezone')}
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
                                {t('account.hide_preview')}
                                <span className="block text-muted">{t('account.hide_preview_hint')}</span>
                            </span>
                        </label>
                        <div className="flex items-center gap-3">
                            <button
                                type="submit"
                                disabled={form.processing || !form.isDirty}
                                aria-busy={form.processing}
                                className="flex min-h-11 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent press hover:bg-accent/85 disabled:cursor-not-allowed disabled:opacity-60 aria-busy:animate-pulse"
                            >
                                {t('common.save')}
                            </button>
                            {form.recentlySuccessful && (
                                <p role="status" className="text-sm text-muted">
                                    {t('common.saved')}
                                </p>
                            )}
                        </div>
                    </form>
                    <TailscaleCard tailscale={tailscale} />
                    <PasswordCard vouched={tailscale.vouches} />
                    <TotpCard totp={totp} vouched={tailscale.vouches} />
                </div>
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
