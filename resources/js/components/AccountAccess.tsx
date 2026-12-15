import { router, useForm, usePage } from '@inertiajs/react';
import { useId, useState } from 'react';

import { Problem, fieldClass } from '@/components/AgentFormParts';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

/** `login`: what `tailscale serve` says of this connection. `linked`: what the `User` linked. `vouches`: they are equal. */
export type Tailscale = { login: string | null; linked: string | null; vouches: boolean };

const card = 'flex flex-col gap-4 rounded-xl border border-line bg-panel p-4';
const button =
    'flex min-h-11 items-center self-start rounded-lg px-4 text-sm font-medium transition-colors duration-200 ease-ui disabled:cursor-not-allowed disabled:opacity-60';

export function TailscaleCard({ tailscale }: { tailscale: Tailscale }) {
    const { t } = useI18n();
    const { errors } = usePage<{ errors: Record<string, string> }>().props;
    const [busy, setBusy] = useState(false);
    const visit = {
        preserveScroll: true,
        onStart: () => setBusy(true),
        onFinish: () => setBusy(false),
    };

    return (
        <section aria-labelledby="tailscale-title" className={card}>
            <h2 id="tailscale-title" className="font-display text-base font-semibold">
                {t('account.tailscale_title')}
            </h2>
            <p className="text-sm text-muted">{t('account.tailscale_intro')}</p>
            <p className="text-sm break-words">
                {tailscale.linked
                    ? t('account.tailscale_linked', { login: tailscale.linked })
                    : tailscale.login
                      ? t('account.tailscale_available', { login: tailscale.login })
                      : t('account.tailscale_absent')}
            </p>
            <Problem text={errors.tailscale} />
            {tailscale.linked ? (
                <button
                    type="button"
                    disabled={busy}
                    onClick={() => router.delete('/tailscale-link', visit)}
                    className={`${button} text-danger hover:bg-canvas`}
                >
                    {t('account.tailscale_unlink')}
                </button>
            ) : (
                tailscale.login && (
                    <button
                        type="button"
                        disabled={busy}
                        onClick={() => router.post('/tailscale-link', {}, visit)}
                        className={`${button} bg-accent text-on-accent hover:bg-accent/85`}
                    >
                        <span className="min-w-0 truncate">
                            {t('account.tailscale_link', { login: tailscale.login })}
                        </span>
                    </button>
                )
            )}
        </section>
    );
}

/** `vouched`: the linked Tailscale login opened this session, so the old password is not asked. */
export function PasswordCard({ vouched }: { vouched: boolean }) {
    const { t } = useI18n();
    const form = useForm({ current_password: '', password: '' });
    const note = useId();
    const currentNote = useId();

    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.put('/password', {
                    preserveScroll: true,
                    onSuccess: () => form.reset(),
                    onError: (errors) => {
                        if (errors.current_password) form.reset('current_password');
                        focusFirstInvalid(errors);
                    },
                });
            }}
            aria-labelledby="password-title"
            className={card}
        >
            <h2 id="password-title" className="font-display text-base font-semibold">
                {t('account.password_title')}
            </h2>
            <p className="text-sm text-muted">{t('account.password_intro')}</p>
            {vouched ? (
                <p className="text-sm text-muted">{t('account.password_vouched')}</p>
            ) : (
                <div className="flex flex-col gap-1 text-sm text-muted">
                    <label className="flex flex-col gap-1">
                        {t('account.current_password')}
                        <input
                            type="password"
                            required
                            name="current_password"
                            autoComplete="current-password"
                            value={form.data.current_password}
                            onChange={(event) => {
                                form.setData('current_password', event.target.value);
                                form.clearErrors('current_password');
                            }}
                            aria-invalid={form.errors.current_password ? true : undefined}
                            aria-describedby={form.errors.current_password ? currentNote : undefined}
                            className={fieldClass}
                        />
                    </label>
                    <div id={currentNote}>
                        <Problem text={form.errors.current_password} />
                    </div>
                </div>
            )}
            <div className="flex flex-col gap-1 text-sm text-muted">
                <label className="flex flex-col gap-1">
                    {t('account.new_password')}
                    <input
                        type="password"
                        name="password"
                        required
                        autoComplete="new-password"
                        minLength={12}
                        maxLength={128}
                        value={form.data.password}
                        onChange={(event) => {
                            form.setData('password', event.target.value);
                            form.clearErrors('password');
                        }}
                        aria-invalid={form.errors.password ? true : undefined}
                        aria-describedby={note}
                        className={fieldClass}
                    />
                </label>
                {form.errors.password ? (
                    <div id={note}>
                        <Problem text={form.errors.password} />
                    </div>
                ) : (
                    <span id={note}>{t('auth.password_hint')}</span>
                )}
            </div>
            <div className="flex items-center gap-3">
                <button
                    type="submit"
                    disabled={form.processing}
                    aria-busy={form.processing}
                    className={`${button} bg-accent text-on-accent hover:bg-accent/85 aria-busy:animate-pulse`}
                >
                    {t('account.change_password')}
                </button>
                {form.recentlySuccessful && (
                    <p role="status" className="text-sm text-muted">
                        {t('common.saved')}
                    </p>
                )}
            </div>
        </form>
    );
}
