import { Form, Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { AUTONOMY_LABEL, AUTONOMY_LEVELS, CliHint } from '@/components/AgentFormParts';
import BudgetBar from '@/components/BudgetBar';
import BudgetForm from '@/components/BudgetForm';
import PairingNotice from '@/components/PairingNotice';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { CLIS } from '@/lib/clis';
import { type Key, type Locale, translate, type Translate, useI18n } from '@/lib/i18n';
import { contains, normalizeAbsolute } from '@/lib/paths';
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

export default function Index({ pair_command, devices }: Props) {
    const { t } = useI18n();
    useStreamEvent('device.updated', () => router.reload({ only: ['devices'] }));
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
                    <p className="text-sm text-muted">{t('devices.pair_intro')}</p>
                    <pre className="rounded-lg bg-canvas p-3 font-mono text-sm break-all whitespace-pre-wrap">
                        {pair_command}
                        {'\n'}regents-device run
                    </pre>
                    <PairingNotice />
                </section>
                {devices.length === 0 && <p className="text-muted">{t('devices.none')}</p>}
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
                    {t('devices.outdated_middle')} <code className="font-mono">regents-device run</code>{' '}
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
                    {t('devices.declare_restart')} <code className="font-mono">regents-device run</code>.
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
                {t('devices.roots_edit_after')} <code className="font-mono">regents-device run</code>
            </p>
        </div>
    );
}

const MAX_FOLDERS = 20;

function checkFolders(roots: string[], folders: string[], locale: Locale): string | null {
    const t: Translate = (key, params) => translate(locale, key, params);
    if (roots.length === 0) {
        return t('devices.no_root_set');
    }
    if (folders.length < 1 || folders.length > MAX_FOLDERS) {
        return t('devices.folder_count');
    }
    const seen = new Set<string>();
    for (const raw of folders) {
        const folder = normalizeAbsolute(raw);
        if (folder === null) {
            return t('devices.bad_path', { path: raw });
        }
        if (!roots.some((root) => contains(root, folder))) {
            return t('devices.outside', { folder });
        }
        if (seen.has(folder)) {
            return t('devices.repeated', { folder });
        }
        seen.add(folder);
    }

    return null;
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

type Policy = { autonomy_cap: AutonomyLevel; approvals_locked: boolean };

const ORDER: AutonomyLevel[] = ['supervised', 'edits_allowed', 'autonomous'];

function PolicyFields({ policy, onChange }: { policy: Policy; onChange: (policy: Policy) => void }) {
    const { t } = useI18n();

    return (
        <fieldset className="flex flex-col gap-2">
            <legend className="pb-1 font-medium">{t('devices.cap')}</legend>
            {AUTONOMY_LEVELS.map((option) => (
                <label key={option.value} className="flex min-h-11 items-start gap-3 rounded-lg border border-line p-3">
                    <input
                        type="radio"
                        name="autonomy_cap"
                        checked={policy.autonomy_cap === option.value}
                        onChange={() => onChange({ ...policy, autonomy_cap: option.value })}
                        className="mt-1 size-4 shrink-0 accent-accent"
                    />
                    <span className="flex min-w-0 flex-col">
                        <span className="font-medium">{t(option.label)}</span>
                        <span className="text-muted">{t(option.hint)}</span>
                    </span>
                </label>
            ))}
            <label className="flex min-h-11 items-center gap-3">
                <input
                    type="checkbox"
                    checked={policy.approvals_locked}
                    onChange={(event) => onChange({ ...policy, approvals_locked: event.target.checked })}
                    className="size-4 accent-accent"
                />
                {t('devices.only_me')}
            </label>
        </fieldset>
    );
}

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
    const form = useForm<Policy>({
        autonomy_cap: grant.autonomy_cap,
        approvals_locked: grant.approvals_locked,
    });
    const above = grant.agents.filter((agent) => ORDER.indexOf(agent.autonomy) > ORDER.indexOf(form.data.autonomy_cap));
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        form.put(`${base}/grants/${grant.id}`, {
            onSuccess: onDone,
            preserveScroll: true,
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <PolicyFields policy={form.data} onChange={(policy) => form.setData(policy)} />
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

function NewGrant({ device, base }: { device: DeviceCard; base: string }) {
    const { t, locale } = useI18n();
    const form = useForm<{ folders: string[] } & Policy>({
        folders: [''],
        autonomy_cap: 'edits_allowed',
        approvals_locked: true,
    });
    const [refusal, setRefusal] = useState<string | null>(null);
    const listId = `roots-${device.id}`;
    const setFolder = (index: number, value: string) => {
        setRefusal(null);
        form.setData(
            'folders',
            form.data.folders.map((folder, at) => (at === index ? value : folder)),
        );
    };
    const submit = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        const folders = form.data.folders.map((folder) => folder.trim()).filter((folder) => folder !== '');
        const problem = checkFolders(device.roots, folders, locale);
        setRefusal(problem);
        if (problem === null) {
            form.transform((data) => ({ ...data, folders }));
            form.post(`${base}/grants`, {
                onSuccess: () => form.setData('folders', ['']),
            });
        }
    };
    const error = refusal ?? form.errors.folders;

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <h3 className="font-medium">{t('devices.new_grant')}</h3>
            <datalist id={listId}>
                {device.roots.map((root) => (
                    <option key={root} value={root} />
                ))}
            </datalist>
            {form.data.folders.map((folder, index) => (
                <input
                    key={index}
                    aria-label={t('devices.folder_n', { n: index + 1 })}
                    list={listId}
                    value={folder}
                    onChange={(event) => setFolder(index, event.target.value)}
                    placeholder={t('devices.path_placeholder')}
                    className={`${field} font-mono`}
                />
            ))}
            {error && (
                <p role="alert" className="text-danger">
                    {error}
                </p>
            )}
            <PolicyFields
                policy={form.data}
                onChange={(policy) => form.setData((current) => ({ ...current, ...policy }))}
            />
            <div className="flex gap-2">
                <button
                    type="button"
                    disabled={form.data.folders.length >= MAX_FOLDERS}
                    onClick={() => form.setData('folders', [...form.data.folders, ''])}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('devices.add_folder')}
                </button>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="min-h-11 rounded-lg border border-line px-4 font-medium hover:bg-canvas disabled:opacity-60"
                >
                    {t('devices.create_grant')}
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
