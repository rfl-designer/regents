import { Form, Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent } from 'react';

import PairingNotice from '@/components/PairingNotice';
import AuthLayout from '@/layouts/AuthLayout';
import { useI18n } from '@/lib/i18n';

type PairingRequest = { hostname: string; platform: 'macos' | 'linux'; user_code: string };

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 font-mono text-base uppercase text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

export default function Pair({ code, request }: { code: string; request?: PairingRequest }) {
    const { t } = useI18n();
    const { errors } = usePage<{ errors: Record<string, string> }>().props;

    const check = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        const typed = new FormData(event.currentTarget).get('code');
        if (typeof typed === 'string') {
            router.visit(`/devices/pair/${encodeURIComponent(typed.trim())}`);
        }
    };

    return (
        <AuthLayout>
            <Head title={t('pair.title')} />
            <h1 className="mb-6 font-display text-xl font-semibold">{t('pair.title')}</h1>
            <form onSubmit={check} className="flex flex-col gap-4">
                <label className="flex flex-col gap-1.5 text-sm font-medium">
                    {t('pair.code')}
                    <input
                        name="code"
                        required
                        defaultValue={code}
                        autoFocus={!request}
                        autoComplete="off"
                        placeholder="XXXX-XXXX"
                        className={input}
                    />
                </label>
                {errors.code && (
                    <p role="alert" className="text-sm text-danger">
                        {errors.code}
                    </p>
                )}
                <button
                    type="submit"
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas"
                >
                    {t('pair.check')}
                </button>
            </form>
            {request && (
                <Form
                    action={`/devices/pair/${request.user_code}`}
                    method="post"
                    className="mt-6 flex flex-col gap-4 border-t border-line pt-6"
                >
                    {({ processing }) => (
                        <>
                            <p className="text-sm text-muted">
                                <span className="font-medium text-ink">{request.hostname}</span> (
                                {PLATFORMS[request.platform]})
                            </p>
                            <p className="text-center font-mono text-4xl font-semibold tracking-widest">
                                {request.user_code}
                            </p>
                            <p className="text-center text-sm">{t('pair.match')}</p>
                            <PairingNotice />
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                            >
                                {t('pair.approve')}
                            </button>
                            <Link
                                href="/"
                                className="flex min-h-11 items-center justify-center text-sm text-muted hover:text-ink"
                            >
                                {t('common.cancel')}
                            </Link>
                        </>
                    )}
                </Form>
            )}
        </AuthLayout>
    );
}
