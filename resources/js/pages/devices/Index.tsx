import { Form, Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { AUTONOMY_LABEL, CliHint } from '@/components/AgentFormParts';
import BudgetBar from '@/components/BudgetBar';
import BudgetForm from '@/components/BudgetForm';
import { NewGrant, type Policy, PolicyFields, RunCapField, type RunCapValue, runCapBody } from '@/components/NewGrant';
import { useGuide } from '@/components/Onboarding';
import PairingNotice from '@/components/PairingNotice';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { CLIS } from '@/lib/clis';
import { type Key, type Locale, useI18n } from '@/lib/i18n';
import { isDone } from '@/lib/onboarding';
import type { AutonomyLevel } from '@/types/agents';
import type { DeviceCard, DeviceState, GrantCard, Inventory } from '@/types/devices';
import type { Shell } from '@/types/shell';

type Props = { pair_command: string; devices: DeviceCard[] };

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const STATES: Record<DeviceState, Key> = {
    online: 'agent.device_online',
    offline: 'agent.device_offline',
    revoked: 'agent.device_revoked',
};

const field =
    'min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

const guideButton =
    'flex min-h-11 items-center self-start rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas';

export default function Index({ pair_command, devices }: Props) {
    const { t } = useI18n();
    useStreamEvent('device.updated', () => router.reload({ only: ['devices'] }));
    const { onboarding, open } = useGuide();
    const waiting = onboarding?.vps?.request && !isDone(onboarding.steps, 'vps') ? onboarding.vps.host : null;
    // The installer also starts the service.
    const installs = pair_command.startsWith('curl');
    const active = devices.filter((device) => device.state !== 'revoked');
    const revoked = devices.filter((device) => device.state === 'revoked');

    return (
        <>
            <Head title={t('shell.my_devices')} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{t('shell.my_devices')}</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <section className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4">
                    <h2 className="font-display text-base font-semibold">{t('pair.title')}</h2>
                    <p className="text-sm text-muted">{t(installs ? 'devices.install_intro' : 'devices.pair_intro')}</p>
                    <pre className="rounded-lg bg-canvas p-3 font-mono text-sm break-all whitespace-pre-wrap">
                        {pair_command}
                        {!installs && '\nregents-device service'}
                    </pre>
                    <PairingNotice />
                </section>
                {waiting && (
                    <button type="button" onClick={() => open('vps')} className={`${guideButton} text-(--warn-fg)`}>
                        {t('guide.vps_awaits', { name: waiting })}
                    </button>
                )}
                {active.length === 0 && (
                    <>
                        <p className="text-muted">{t('devices.none')}</p>
                        {onboarding && (
                            <button type="button" onClick={() => open('device')} className={guideButton}>
                                {t('guide.device')}
                            </button>
                        )}
                    </>
                )}
                <ul className="flex flex-col gap-3">
                    {active.map((device) => (
                        <li key={device.id}>
                            <Card device={device} />
                        </li>
                    ))}
                </ul>
                {revoked.length > 0 && (
                    <details>
                        <summary className="flex min-h-11 cursor-pointer items-center text-sm text-muted">
                            {t('devices.revoked', { count: revoked.length })}
                        </summary>
                        <ul className="flex flex-col gap-3">
                            {revoked.map((device) => (
                                <li key={device.id}>
                                    <Card device={device} />
                                </li>
                            ))}
                        </ul>
                    </details>
                )}
            </div>
        </>
    );
}

function Card({ device }: { device: DeviceCard }) {
    const { t, locale } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const base = `/workspaces/${shell.workspace.id}/devices/${device.id}`;
    const revoked = device.state === 'revoked';

    return (
        <article className="flex flex-col gap-3 rounded-xl border border-line bg-panel p-4">
            <Form action={base} method="put" className="flex flex-wrap gap-2">
                {({ errors, processing }) => (
                    <>
                        <label className="sr-only" htmlFor={`name-${device.id}`}>
                            {t('devices.name_label')}
                        </label>
                        <input
                            id={`name-${device.id}`}
                            name="name"
                            required
                            maxLength={80}
                            defaultValue={device.name}
                            disabled={revoked}
                            className={`${field} basis-64`}
                        />
                        {!revoked && (
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-11 shrink-0 rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60"
                            >
                                {t('devices.rename')}
                            </button>
                        )}
                        {errors.name && (
                            <p role="alert" className="text-sm text-danger">
                                {errors.name}
                            </p>
                        )}
                    </>
                )}
            </Form>
            <Link
                href={base}
                className="flex min-h-11 items-center self-start text-sm font-medium text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
            >
                {t('devices.open')}
            </Link>
            <p className="text-sm text-muted">
                {PLATFORMS[device.platform]}
                {device.daemon_version && ` · ${t('devices.daemon', { version: device.daemon_version })}`}
                {' · '}
                <span className="font-medium text-ink">{t(STATES[device.state])}</span>
                {device.last_connected_at &&
                    ` · ${t(device.state === 'online' ? 'devices.connected' : 'devices.last_connected', { when: formatRelative(device.last_connected_at, locale) })}`}
            </p>
            {device.outdated && (
                <p className="text-sm text-danger">
                    {t('devices.outdated_before')} <code className="font-mono">regents-device</code>{' '}
                    {t('devices.outdated_middle')} <code className="font-mono">regents-device service</code>{' '}
                    {t('devices.outdated_after')}
                </p>
            )}
            {!revoked && <InventoryLine inventory={device.inventory} />}
            {!revoked && (
                <p className="text-sm text-muted">
                    {t('devices.local_mcp')}{' '}
                    <span className="font-mono">
                        {device.inventory?.mcp_servers?.join(', ') ?? t('devices.local_mcp_none')}
                    </span>
                    . {t('devices.declare_before')} <code className="font-mono">{t('devices.declare_command')}</code>{' '}
                    {t('devices.declare_restart')} <code className="font-mono">regents-device service</code>.
                </p>
            )}
            {!revoked && <Roots roots={device.roots} />}
            {!revoked && <Grants device={device} base={base} />}
            {!revoked && (
                <Form
                    action={base}
                    method="delete"
                    onBefore={() => window.confirm(t('devices.revoke_confirm', { name: device.name }))}
                >
                    {({ processing }) => (
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex min-h-11 items-center rounded-lg px-4 text-sm font-medium text-danger hover:bg-canvas disabled:opacity-60"
                        >
                            {t('devices.revoke')}
                        </button>
                    )}
                </Form>
            )}
        </article>
    );
}

function InventoryLine({ inventory }: { inventory: Inventory | null }) {
    const { t } = useI18n();
    if (!inventory) {
        return null;
    }

    return (
        <ul className="flex flex-col gap-1 text-sm text-muted" aria-label={t('devices.clis')}>
            {CLIS.map((cli) => {
                const { installed, version, logged_in } = inventory[cli];

                return (
                    <li key={cli} className="flex flex-wrap items-baseline gap-x-2">
                        <span
                            aria-hidden
                            className={`size-2 shrink-0 self-center rounded-full ${installed && logged_in ? 'bg-accent' : 'border border-line'}`}
                        />
                        <code className="font-mono text-ink">{cli}</code>
                        {!installed && (
                            <span>
                                {t('devices.not_installed')} <CliHint cli={cli} problem="missing" />
                            </span>
                        )}
                        {installed && logged_in && <span>{t('devices.with_login', { version: version ?? '' })}</span>}
                        {installed && !logged_in && (
                            <span>
                                {t('devices.no_login')} <CliHint cli={cli} problem="logged_out" />
                            </span>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}

function Roots({ roots }: { roots: string[] }) {
    const { t } = useI18n();

    return (
        <div className="flex flex-col gap-1 text-sm">
            <p className="font-medium">{t('devices.roots')}</p>
            {roots.length === 0 ? (
                <p className="text-muted">{t('devices.no_roots')}</p>
            ) : (
                <ul className="font-mono text-muted">
                    {roots.map((root) => (
                        <li key={root}>{root}</li>
                    ))}
                </ul>
            )}
            <p className="text-muted">
                {t('devices.roots_edit_before')} <code className="font-mono">{t('devices.roots_command')}</code>{' '}
                {t('devices.roots_edit_after')} <code className="font-mono">regents-device service</code>
            </p>
        </div>
    );
}

function Grants({ device, base }: { device: DeviceCard; base: string }) {
    const { t } = useI18n();

    return (
        <section className="flex flex-col gap-3 text-sm">
            <h3 className="font-medium">{t('devices.grants')}</h3>
            {device.grants.length === 0 ? (
                <p className="text-muted">{t('devices.no_grants')}</p>
            ) : (
                <ul className="flex flex-col gap-2">
                    {device.grants.map((grant) => (
                        <GrantRow key={grant.id} grant={grant} base={base} />
                    ))}
                </ul>
            )}
            <NewGrant device={device} base={base} />
        </section>
    );
}

const ORDER: AutonomyLevel[] = ['supervised', 'edits_allowed', 'autonomous'];

function GrantRow({ grant, base }: { grant: GrantCard; base: string }) {
    const { t } = useI18n();
    const [editing, setEditing] = useState(false);
    const revoke = () => {
        const agents = grant.agents.map((agent) => agent.name).join(', ');
        if (window.confirm(t('devices.revoke_grant_confirm', { agents: agents || t('devices.none_agents') }))) {
            router.delete(`${base}/grants/${grant.id}`);
        }
    };

    return (
        <li className="flex flex-col gap-2 rounded-lg border border-line p-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex min-w-60 flex-1 flex-col gap-1">
                    <ul className="font-mono text-muted">
                        {grant.folders.map((folder) => (
                            <li key={folder} className="break-all">
                                {folder}
                            </li>
                        ))}
                    </ul>
                    <p className="text-muted">
                        {t('devices.cap_line', { level: t(AUTONOMY_LABEL[grant.autonomy_cap]) })}
                        {grant.approvals_locked && ` · ${t('devices.only_me')}`}
                    </p>
                    {grant.run_cap !== null && (
                        <p className="text-muted">{t('devices.run_cap_line', { count: grant.run_cap })}</p>
                    )}
                    {grant.budget ? (
                        <BudgetBar budget={grant.budget} label={t('devices.grant_budget')} />
                    ) : (
                        <p className="text-muted">{t('devices.budget_none')}</p>
                    )}
                </div>
                <div className="flex shrink-0 flex-wrap justify-end">
                    <button
                        type="button"
                        onClick={() => setEditing((open) => !open)}
                        aria-expanded={editing}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium hover:bg-canvas"
                    >
                        {t('common.edit')}
                    </button>
                    <button
                        type="button"
                        onClick={revoke}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm font-medium text-danger hover:bg-canvas"
                    >
                        {t('invitations.revoke')}
                    </button>
                </div>
            </div>
            {editing && (
                <>
                    <EditGrant grant={grant} base={base} onDone={() => setEditing(false)} />
                    <div className="border-t border-line pt-3">
                        <BudgetForm
                            url={`${base}/grants/${grant.id}/budget`}
                            budget={grant.budget}
                            title={t('devices.grant_budget')}
                            onDone={() => setEditing(false)}
                        />
                    </div>
                </>
            )}
        </li>
    );
}

function EditGrant({ grant, base, onDone }: { grant: GrantCard; base: string; onDone: () => void }) {
    const { t } = useI18n();
    const form = useForm<Policy & RunCapValue>({
        autonomy_cap: grant.autonomy_cap,
        approvals_locked: grant.approvals_locked,
        run_cap: grant.run_cap?.toString() ?? '',
    });
    const above = grant.agents.filter((agent) => ORDER.indexOf(agent.autonomy) > ORDER.indexOf(form.data.autonomy_cap));
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, ...runCapBody(data) }));
        form.put(`${base}/grants/${grant.id}`, {
            onSuccess: onDone,
            preserveScroll: true,
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <PolicyFields
                policy={form.data}
                onChange={(policy) => form.setData((current) => ({ ...current, ...policy }))}
            />
            <RunCapField
                value={form.data.run_cap}
                error={form.errors.run_cap}
                onChange={(run_cap) => form.setData('run_cap', run_cap)}
            />
            {above.length > 0 && (
                <p role="status" className="text-muted">
                    {t('devices.above_cap', { agents: above.map((agent) => agent.name).join(', ') })}
                </p>
            )}
            <div className="flex justify-end gap-2">
                <button type="button" onClick={onDone} className="min-h-11 rounded-lg px-4 text-muted hover:text-ink">
                    {t('common.cancel')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('devices.save_autonomy')}
                </button>
            </div>
        </form>
    );
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
    ['day', 86_400],
    ['hour', 3_600],
    ['minute', 60],
];

function formatRelative(value: string, locale: Locale): string {
    const seconds = Math.round((new Date(value).getTime() - Date.now()) / 1000);
    const formatter = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
    const [unit, size] = UNITS.find(([, size]) => Math.abs(seconds) >= size) ?? ['second', 1];

    return formatter.format(Math.round(seconds / size), unit);
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
