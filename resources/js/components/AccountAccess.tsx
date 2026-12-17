import { router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, type Ref, useEffect, useId, useRef, useState } from 'react';

import { Problem, fieldClass } from '@/components/AgentFormParts';
import { CheckIcon, ChevronIcon } from '@/components/Icons';
import { focusFirstInvalid } from '@/lib/formErrors';
import { useI18n } from '@/lib/i18n';

/** `login`: what `tailscale serve` says of this connection. `linked`: what the `User` linked. `vouches`: they are equal. */
export type Tailscale = {
    login: string | null;
    linked: string | null;
    vouches: boolean;
};

const card = 'flex flex-col gap-4 rounded-xl border border-line bg-panel p-4';
const buttonShape =
    'flex min-h-11 items-center self-start rounded-lg px-4 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-60';
const button = `${buttonShape} transition-colors duration-200 ease-ui`;
const pressButton = `${buttonShape} press`;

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

/** `enrollment`: only while the TOTP is `pending`, the one prop that carries the secret. */
export type Enrollment = { secret: string; uri: string; qr_svg: string };
export type Totp = { active: boolean; public_access: boolean; enrollment: Enrollment | null };

/** The QR code, the secret as text and the field of the code. The page that holds it owns the form. */
export function TotpEnrollment({
    enrollment,
    code,
    onCode,
    error,
    processing,
    onSubmit,
    fieldRef,
    startRef,
    stacked = false,
    children,
}: {
    enrollment: Enrollment;
    code: string;
    onCode: (code: string) => void;
    error: string | undefined;
    processing: boolean;
    onSubmit: () => void;
    /** The page focuses the field again after each refused code. */
    fieldRef?: Ref<HTMLInputElement>;
    /** The first step, where the page puts the focus when the enrollment opens. */
    startRef?: Ref<HTMLParagraphElement>;
    /** One column at every width: for a narrow card, such as the sign-up pages, where a row has no room. */
    stacked?: boolean;
    children?: ReactNode;
}) {
    const { t } = useI18n();
    const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle');
    const errorId = useId();
    const secretText = useRef<HTMLElement>(null);
    const grouped = enrollment.secret.match(/.{1,4}/g)?.join(' ') ?? enrollment.secret;

    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                onSubmit();
            }}
            className="flex flex-col gap-4"
        >
            <Step number={1} stepRef={startRef}>
                {t('totp.scan')}
            </Step>
            <div className={`group/scan flex flex-col gap-4 sm:pl-9 ${stacked ? '' : 'sm:flex-row sm:items-center'}`}>
                {/* CSS hides the QR code in the same frame the key opens; a state would do it one frame later, in two jumps. */}
                <div
                    role="img"
                    aria-label={t('totp.qr_label')}
                    className={`size-48 shrink-0 self-center overflow-hidden rounded-lg border border-line bg-white p-2 group-has-[details[open]]/scan:hidden ${stacked ? '' : 'sm:self-start'} [@media(max-height:480px)]:size-32 [&>svg]:size-full`}
                    // The SVG comes from the server (crate `qrcode`), never from what a person typed.
                    dangerouslySetInnerHTML={{ __html: enrollment.qr_svg }}
                />
                <div className={`flex min-w-0 flex-col gap-2 ${stacked ? '' : 'sm:flex-1'}`}>
                    <a
                        href={enrollment.uri}
                        className={`${pressButton} border border-line py-2 hover:bg-canvas ${stacked ? 'w-full justify-center text-center text-balance' : ''}`}
                    >
                        {t('totp.open_app')}
                    </a>
                    <details className="group min-w-0 text-sm">
                        <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 font-medium text-ink [&::-webkit-details-marker]:hidden">
                            <span
                                aria-hidden="true"
                                className="flex text-muted motion-safe:transition-transform motion-safe:duration-150 motion-safe:ease-ui group-open:rotate-90"
                            >
                                <ChevronIcon />
                            </span>
                            {t('totp.secret_hint')}
                        </summary>
                        <div className="flex flex-col gap-2 pt-1">
                            <p className="text-muted">{t('totp.paste_hint')}</p>
                            <code
                                ref={secretText}
                                className="rounded-lg border border-line bg-canvas px-3 py-2 font-mono text-sm break-words text-ink select-all"
                            >
                                {grouped}
                            </code>
                            <button
                                type="button"
                                onClick={async () => {
                                    try {
                                        await navigator.clipboard.writeText(enrollment.secret);
                                        setCopy('copied');
                                    } catch {
                                        if (secretText.current)
                                            window.getSelection()?.selectAllChildren(secretText.current);
                                        setCopy('failed');
                                    }
                                    window.setTimeout(() => setCopy('idle'), 2000);
                                }}
                                className={`${pressButton} border border-line hover:bg-canvas`}
                            >
                                {/* Both labels share one cell, so the button keeps its width when the label changes. */}
                                <span className="grid">
                                    <span className={`col-start-1 row-start-1 ${copy === 'copied' ? 'invisible' : ''}`}>
                                        {t('totp.copy_secret')}
                                    </span>
                                    <span className={`col-start-1 row-start-1 ${copy === 'copied' ? '' : 'invisible'}`}>
                                        ✓ {t('totp.copied')}
                                    </span>
                                </span>
                            </button>
                            <p role="status" className="min-h-5 text-sm text-muted">
                                {copy === 'failed' && t('totp.copy_failed')}
                            </p>
                        </div>
                    </details>
                </div>
            </div>
            <Step number={2}>{t('totp.type_code')}</Step>
            <div className="flex flex-col gap-1 text-sm sm:pl-9">
                <label className="flex flex-col gap-1 text-muted">
                    {t('totp.code')}
                    <input
                        ref={fieldRef}
                        type="text"
                        required
                        inputMode="numeric"
                        autoComplete="one-time-code"
                        enterKeyHint="go"
                        pattern="[0-9]{6}"
                        readOnly={processing}
                        value={code}
                        onChange={(event) => onCode(event.target.value.replace(/\D/g, '').slice(0, 6))}
                        aria-invalid={error ? true : undefined}
                        aria-describedby={error ? errorId : undefined}
                        className={`${fieldClass} max-w-48 border-muted/60! font-mono tracking-[0.3em]`}
                    />
                </label>
                {/* The line is always there, so a refused code does not push the button down. */}
                <span id={errorId} role="alert" className="min-h-5 text-danger">
                    {error}
                </span>
            </div>
            <div className="flex flex-wrap items-center gap-3 sm:pl-9">
                <button
                    type="submit"
                    disabled={processing || code.length !== 6}
                    aria-busy={processing}
                    className={`${pressButton} bg-accent text-on-accent hover:bg-accent/85 aria-busy:motion-safe:animate-pulse ${stacked ? 'w-full justify-center' : ''}`}
                >
                    {t('totp.confirm')}
                </button>
                {children}
            </div>
        </form>
    );
}

function Step({
    number,
    stepRef,
    children,
}: {
    number: number;
    stepRef?: Ref<HTMLParagraphElement>;
    children: ReactNode;
}) {
    return (
        <p
            ref={stepRef}
            tabIndex={stepRef ? -1 : undefined}
            className="flex items-start gap-3 text-sm text-ink outline-none"
        >
            <span
                aria-hidden="true"
                className="flex size-6 shrink-0 items-center justify-center rounded-full bg-accent/15 text-xs font-semibold text-accent"
            >
                {number}
            </span>
            <span className="pt-0.5">{children}</span>
        </p>
    );
}

/** `vouched`: the linked Tailscale login opened this session, so removing asks no password. */
export function TotpCard({ totp, vouched }: { totp: Totp; vouched: boolean }) {
    const { t } = useI18n();
    const { errors } = usePage<{ errors: Record<string, string> }>().props;
    const confirm = useForm({ code: '' });
    const removal = useForm({ current_password: '' });
    const [busy, setBusy] = useState(false);
    const codeField = useRef<HTMLInputElement>(null);
    const activeStatus = useRef<HTMLParagraphElement>(null);
    const start = useRef<HTMLParagraphElement>(null);
    const enroll = useRef<HTMLButtonElement>(null);
    const pending = totp.enrollment !== null;
    const [check, setCheck] = useState<'checking' | 'done' | 'failed'>('checking');
    const lastCheck = useRef(0);
    const [confirming, setConfirming] = useState(false);
    const confirmRemoval = useRef<HTMLButtonElement>(null);
    const [removed, setRemoved] = useState(false);
    const focusStart = useRef(false);
    // A page with the secret may come back from the history or from a tab left open: the secret shows only after the
    // server says the TOTP is still pending, and a hidden tab asks again when it comes back.
    const recheck = () => {
        const id = ++lastCheck.current;
        let done = false;
        setCheck('checking');
        router.reload({
            only: ['totp'],
            onSuccess: () => {
                done = true;
                if (id === lastCheck.current) setCheck('done');
            },
            onFinish: () => {
                if (!done && id === lastCheck.current) setCheck('failed');
            },
        });
    };
    useEffect(() => {
        if (!pending) return;
        recheck();
        const refresh = () => {
            if (document.visibilityState === 'visible') recheck();
            else setCheck('checking');
        };
        document.addEventListener('visibilitychange', refresh);
        // Another window or device may confirm or cancel while this one stays on screen.
        const poll = window.setInterval(() => {
            if (document.visibilityState === 'visible') router.reload({ only: ['totp'] });
        }, 30_000);
        return () => {
            document.removeEventListener('visibilitychange', refresh);
            window.clearInterval(poll);
        };
    }, [pending]);
    // A request lost on the way may still have reached the server: the card reads the state again again after 5 s and when back online.
    useEffect(
        () =>
            router.on('networkError', () => {
                const reread = () => router.reload({ only: ['totp'] });
                window.addEventListener('online', reread, { once: true });
                window.setTimeout(reread, 5_000);
            }),
        [],
    );
    useEffect(() => {
        if (check !== 'done' || !focusStart.current) return;
        focusStart.current = false;
        start.current?.focus();
        start.current?.scrollIntoView({ block: 'nearest' });
    }, [check]);
    const sendCode = () =>
        confirm.put('/totp', {
            preserveScroll: true,
            onSuccess: () => {
                // Inertia keeps the accepted code as the default; a later enrollment starts empty.
                confirm.setDefaults('code', '');
                confirm.reset('code');
                window.setTimeout(() => activeStatus.current?.focus());
            },
            // A lost connection keeps the code on screen; a refused code is gone and the field waits for the next one.
            onError: () => {
                confirm.reset('code');
                window.setTimeout(() => {
                    codeField.current?.focus();
                    codeField.current?.scrollIntoView({ block: 'center' });
                });
            },
        });
    const visit = (focus: () => HTMLElement | null) => ({
        preserveScroll: true,
        onStart: () => setBusy(true),
        onSuccess: () => {
            confirm.reset();
            window.setTimeout(() => {
                const target = focus();
                target?.focus();
                target?.scrollIntoView({ block: 'nearest' });
            });
        },
        onFinish: () => {
            setBusy(false);
            confirm.clearErrors();
        },
    });

    return (
        <section aria-labelledby="totp-title" className={card}>
            <h2 id="totp-title" className="font-display text-base font-semibold">
                {t('totp.title')}
            </h2>
            {!totp.enrollment && <p className="text-sm text-muted">{t('totp.intro')}</p>}
            <p className="text-sm text-muted">
                {t(
                    !totp.public_access
                        ? 'two_factor.public_off'
                        : totp.active
                          ? 'two_factor.public_on_with_totp'
                          : 'two_factor.public_on_without_totp',
                )}
            </p>
            {totp.active ? (
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (vouched && !confirming) {
                            setConfirming(true);
                            window.setTimeout(() => confirmRemoval.current?.focus());
                            return;
                        }
                        removal.delete('/totp', {
                            preserveScroll: true,
                            onSuccess: () => {
                                setRemoved(true);
                                setConfirming(false);
                                removal.reset('current_password');
                                window.setTimeout(() => enroll.current?.focus());
                            },
                            onError: () => removal.reset('current_password'),
                        });
                    }}
                    className="flex flex-col gap-4"
                >
                    <p
                        ref={activeStatus}
                        tabIndex={-1}
                        role="status"
                        className="reveal flex items-center gap-3 self-start rounded-lg border border-accent/30 bg-accent/10 px-3 py-2 text-sm font-medium text-ink outline-none focus-visible:ring-2 focus-visible:ring-accent"
                    >
                        <span
                            aria-hidden="true"
                            className="plan-decided flex size-6 items-center justify-center rounded-full bg-accent text-on-accent"
                        >
                            <CheckIcon />
                        </span>
                        {t('totp.active')}
                    </p>
                    <p className="text-sm text-muted">
                        {t('totp.remove_intro')} {vouched && t('totp.remove_vouched')}
                    </p>
                    {!vouched && (
                        <label className="flex flex-col gap-1 text-sm text-muted">
                            {t('account.current_password')}
                            <input
                                type="password"
                                required
                                autoComplete="current-password"
                                value={removal.data.current_password}
                                onChange={(event) => removal.setData('current_password', event.target.value)}
                                className={fieldClass}
                            />
                            <Problem text={removal.errors.current_password} />
                        </label>
                    )}
                    {confirming ? (
                        <div className="flex flex-wrap items-center gap-3">
                            <button
                                ref={confirmRemoval}
                                type="submit"
                                disabled={removal.processing}
                                aria-busy={removal.processing}
                                className={`${button} border border-danger text-danger hover:bg-canvas aria-busy:motion-safe:animate-pulse`}
                            >
                                {t('totp.remove_confirm')}
                            </button>
                            <button
                                type="button"
                                disabled={removal.processing}
                                onClick={() => setConfirming(false)}
                                className={`${button} hover:bg-canvas`}
                            >
                                {t('totp.remove_back')}
                            </button>
                        </div>
                    ) : (
                        <button
                            type="submit"
                            disabled={removal.processing}
                            aria-busy={removal.processing}
                            className={`${button} border border-line text-danger hover:bg-canvas aria-busy:motion-safe:animate-pulse`}
                        >
                            {t('totp.remove')}
                        </button>
                    )}
                </form>
            ) : totp.enrollment && check === 'failed' ? (
                <div className="flex flex-col items-start gap-3">
                    <p role="alert" className="text-sm text-danger">
                        {t('totp.check_failed')}
                    </p>
                    <button type="button" onClick={recheck} className={`${button} border border-line hover:bg-canvas`}>
                        {t('totp.retry')}
                    </button>
                </div>
            ) : totp.enrollment && check !== 'done' ? (
                <p role="status" className="text-sm text-muted">
                    {t('totp.checking')}
                </p>
            ) : totp.enrollment ? (
                <TotpEnrollment
                    enrollment={totp.enrollment}
                    code={confirm.data.code}
                    onCode={(code) => confirm.setData('code', code)}
                    error={confirm.errors.code}
                    processing={confirm.processing}
                    fieldRef={codeField}
                    startRef={start}
                    onSubmit={sendCode}
                >
                    <button
                        type="button"
                        disabled={busy || confirm.processing}
                        onClick={() =>
                            router.delete(
                                '/totp/enrollment',
                                visit(() => enroll.current),
                            )
                        }
                        className={`${button} hover:bg-canvas`}
                    >
                        {t('totp.cancel')}
                    </button>
                </TotpEnrollment>
            ) : (
                <>
                    <p role="status" className="text-sm">
                        {removed ? t('totp.removed') : t('totp.absent')}
                    </p>
                    <Problem text={errors.code} />
                    <button
                        ref={enroll}
                        type="button"
                        disabled={busy}
                        aria-busy={busy}
                        onClick={() => {
                            setRemoved(false);
                            focusStart.current = true;
                            router.post(
                                '/totp',
                                {},
                                visit(() => null),
                            );
                        }}
                        className={`${button} bg-accent text-on-accent hover:bg-accent/85 aria-busy:motion-safe:animate-pulse`}
                    >
                        {t('totp.enroll')}
                    </button>
                </>
            )}
        </section>
    );
}
