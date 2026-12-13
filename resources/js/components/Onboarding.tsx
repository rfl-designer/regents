import { router, useForm, useHttp, usePage, usePoll } from '@inertiajs/react';
import { createContext, type ReactNode, useCallback, useContext, useMemo, useRef, useState } from 'react';

import { drawerClass, fieldClass, Problem } from '@/components/AgentFormParts';
import { InvitationForm, InvitationList } from '@/components/Invitations';
import { NewAgentForm } from '@/components/NewAgentDrawer';
import { NewGrant } from '@/components/NewGrant';
import PairingNotice from '@/components/PairingNotice';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import { closeOnBackdrop, ownClose } from '@/lib/dialogs';
import { type Key, useI18n } from '@/lib/i18n';
import {
    blockers,
    isDone,
    nextStep,
    type Onboarding,
    progress,
    resolve,
    type Step,
    type StepId,
} from '@/lib/onboarding';
import type { Shell } from '@/types/shell';

/** The name in the list, the title of the drawer and the sentence under it. */
const TEXTS: Record<StepId, { name: Key; title: Key; lead: Key }> = {
    vps: { name: 'guide.vps', title: 'guide.vps_title', lead: 'guide.vps_lead' },
    device: { name: 'guide.device', title: 'guide.device_title', lead: 'guide.device_lead' },
    grant: { name: 'guide.grant', title: 'guide.grant_title', lead: 'guide.grant_lead' },
    agent: { name: 'guide.agent', title: 'guide.agent_title', lead: 'guide.agent_lead' },
    invitation: { name: 'guide.invitation', title: 'guide.invitation_title', lead: 'guide.invitation_lead' },
    run: { name: 'guide.run', title: 'guide.run_title', lead: 'guide.run_lead' },
};

const HINT: Record<StepId, Key> = {
    vps: 'guide.hint_vps',
    device: 'guide.hint_optional',
    grant: 'guide.hint_needed',
    agent: 'guide.hint_needed',
    invitation: 'guide.hint_optional',
    run: 'guide.hint_run',
};

const REQUIRED: Partial<Record<StepId, Key>> = {
    grant: 'guide.requires_device',
    agent: 'guide.requires_grant',
    run: 'guide.requires_agent',
};

const PLATFORMS = { macos: 'macOS', linux: 'Linux' };

const primary =
    'flex min-h-11 items-center justify-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent press disabled:opacity-60';
const secondary =
    'flex min-h-11 items-center justify-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-canvas disabled:opacity-60';

/** What the `Composer` of the general `Channel` does once it is on screen: take the focus, or the mention too. */
type Wanted = 'focus' | 'fill' | null;

type Guide = {
    onboarding: Onboarding | null;
    open: (step: StepId) => void;
    wanted: Wanted;
    consume: () => void;
};

const GuideContext = createContext<Guide>({
    onboarding: null,
    open: () => undefined,
    wanted: null,
    consume: () => undefined,
});

export function useGuide(): Guide {
    return useContext(GuideContext);
}

/**
 * Holds the drawer of the guide, which stays open while the page under it reloads. `showMain` puts the conversation
 * on the screen of a phone.
 */
export function GuideProvider({ showMain, children }: { showMain: () => void; children: ReactNode }) {
    const page = usePage<{ shell: Shell }>();
    const { onboarding, workspace } = page.props.shell;
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const [at, setAt] = useState<{ step: StepId; goal: StepId } | null>(null);
    const [wanted, setWanted] = useState<Wanted>(null);
    const consume = useCallback(() => setWanted(null), []);
    const open = useCallback((step: StepId) => {
        setAt({ step, goal: step });
        dialog.current?.showModal();
    }, []);
    const guide = useMemo(() => ({ onboarding, open, wanted, consume }), [onboarding, open, wanted, consume]);
    useStreamEvent('device.updated', () => {
        if (onboarding) {
            router.reload({ only: ['shell'] });
        }
    });

    const generalUrl = `/workspaces/${workspace.id}/channels/${onboarding?.general_channel_id}`;
    const compose = (next: Wanted) => {
        // Closing gives the focus back to what opened the drawer, so it comes before the `Composer` takes it.
        dialog.current?.close();
        showMain();
        setWanted(next);
        if (page.url.split('?')[0] !== generalUrl) {
            router.visit(generalUrl);
        }
    };

    // The end of a step on the way to another one opens what is missing next.
    const step =
        onboarding && at
            ? at.step !== at.goal && isDone(onboarding.steps, at.step)
                ? resolve(onboarding.steps, at.goal)
                : at.step
            : null;
    const name = onboarding?.vps?.host ?? '';

    return (
        <GuideContext.Provider value={guide}>
            {children}
            <dialog
                ref={dialog}
                aria-labelledby="guide-title"
                onClose={ownClose(() => setAt(null))}
                {...closeOnBackdrop}
                className={drawerClass}
            >
                {onboarding && at && step && (
                    <div className="flex flex-col gap-4 text-sm">
                        <div className="flex items-start justify-between gap-2">
                            <h2 id="guide-title" className="min-w-0 font-display text-lg font-semibold">
                                {t(TEXTS[step].title, { name })}
                            </h2>
                            <button
                                type="button"
                                onClick={() => dialog.current?.close()}
                                className="min-h-11 shrink-0 rounded-lg px-3 text-muted hover:text-ink"
                            >
                                {t('common.close')}
                            </button>
                        </div>
                        <p className="text-muted">{t(TEXTS[step].lead)}</p>
                        <StepBody
                            key={step}
                            step={step}
                            onboarding={onboarding}
                            workspaceId={workspace.id}
                            onGo={(next) => setAt({ step: next, goal: at.goal })}
                            onOpen={(next) => setAt({ step: next, goal: next })}
                            onClose={() => dialog.current?.close()}
                            onCompose={compose}
                        />
                    </div>
                )}
            </dialog>
        </GuideContext.Provider>
    );
}

type BodyProps = {
    step: StepId;
    onboarding: Onboarding;
    workspaceId: number;
    /** Goes to a step that this one needs, and comes back. */
    onGo: (step: StepId) => void;
    onOpen: (step: StepId) => void;
    onClose: () => void;
    onCompose: (wanted: Wanted) => void;
};

function StepBody({ step, onboarding, workspaceId, onGo, onOpen, onClose, onCompose }: BodyProps) {
    const { t } = useI18n();
    const { steps, vps } = onboarding;
    const name = vps?.host ?? '';
    const needs = blockers(steps, step);
    const current = steps.find((item) => item.id === step);
    const next = nextStep(steps);

    if (needs.length > 0) {
        return (
            <div className="flex flex-col gap-3 rounded-lg border border-(--warn-border) bg-(--warn-bg) p-3">
                <p className="font-medium text-(--warn-fg)">{REQUIRED[step] && t(REQUIRED[step])}</p>
                {needs.map((need) => (
                    <button
                        key={need}
                        type="button"
                        // The need may be blocked too: the first missing step comes first.
                        onClick={() => onGo(resolve(steps, need))}
                        className={secondary}
                    >
                        {t(TEXTS[need].name, { name })}
                    </button>
                ))}
            </div>
        );
    }

    const base = `/workspaces/${workspaceId}`;

    return (
        <>
            {current?.done && step !== 'invitation' ? (
                <>
                    <p role="status" className="rounded-lg border border-line bg-canvas p-3">
                        <span aria-hidden="true">✓ </span>
                        {t('guide.done')}
                    </p>
                    {step === 'vps' && <Connecting onboarding={onboarding} />}
                </>
            ) : (
                <>
                    {step === 'vps' && vps && <PairVps vps={vps} command={onboarding.pair_command} />}
                    {step === 'device' && <PairDevice command={onboarding.pair_command} />}
                    {step === 'grant' && <Grant onboarding={onboarding} base={base} />}
                    {step === 'agent' && (
                        <NewAgentForm
                            firstRun
                            workspaceId={workspaceId}
                            onCancel={onClose}
                            onCreated={(invited) => (invited ? onCompose('focus') : onOpen('run'))}
                        />
                    )}
                    {step === 'invitation' && (
                        <>
                            <InvitationForm base={base} canInviteAdmins />
                            <InvitationList base={base} invitations={onboarding.invitations} />
                        </>
                    )}
                    {step === 'run' && <FirstRun onboarding={onboarding} base={base} onCompose={onCompose} />}
                </>
            )}
            {current?.done && next && next !== step && (
                <button type="button" onClick={() => onOpen(next)} className={primary}>
                    {t('guide.next', { step: t(TEXTS[next].name, { name }) })}
                </button>
            )}
            {current && !current.done && !current.deferred && step !== 'run' && (
                <button
                    type="button"
                    onClick={() =>
                        router.put(
                            `${base}/onboarding`,
                            { deferred: [...steps.filter((item) => item.deferred).map((item) => item.id), step] },
                            { preserveScroll: true, onSuccess: onClose },
                        )
                    }
                    className="min-h-11 self-start rounded-lg px-3 text-muted hover:text-ink"
                >
                    {t('guide.later')}
                </button>
            )}
        </>
    );
}

function Command({ children }: { children: ReactNode }) {
    return (
        <pre className="rounded-lg border border-line bg-canvas p-3 font-mono text-sm break-all whitespace-pre-wrap">
            {children}
        </pre>
    );
}

/** The daemon was approved and its first connection did not arrive yet. */
function Connecting({ onboarding }: { onboarding: Onboarding }) {
    const { t } = useI18n();
    const waiting = onboarding.devices.filter((device) => !device.connected_once);

    return waiting.map((device) => (
        <p key={device.id} role="status" className="text-(--warn-fg)">
            {t('guide.connecting', { name: device.name })}
        </p>
    ));
}

function Approve({ code, onError }: { code: string; onError?: (message: string) => void }) {
    const { t } = useI18n();
    const form = useForm({});
    const errors: Partial<Record<string, string>> = form.errors;

    return (
        <>
            {!onError && <Problem text={errors.code} />}
            <button
                type="button"
                disabled={form.processing}
                onClick={() =>
                    form.put(`/pairing-requests/${code}`, {
                        preserveScroll: true,
                        onError: (refused: Partial<Record<string, string>>) => onError?.(refused.code ?? ''),
                    })
                }
                className={primary}
            >
                {t('pair.approve')}
            </button>
        </>
    );
}

function Code({ name, platform, code }: { name: string; platform: 'macos' | 'linux'; code: string }) {
    const { t } = useI18n();

    return (
        <>
            <p className="text-muted">
                <span className="font-medium text-ink">{name}</span> ({PLATFORMS[platform]})
            </p>
            <p className="text-center font-mono text-3xl font-semibold tracking-widest">{code}</p>
            <p className="text-center">{t('pair.match')}</p>
            <PairingNotice />
        </>
    );
}

function PairVps({ vps, command }: { vps: NonNullable<Onboarding['vps']>; command: string }) {
    const { t } = useI18n();
    // No event tells that a daemon asked for a pairing: until then nobody owns it.
    usePoll(5000, { only: ['shell'] });

    if (vps.request === null) {
        return (
            <>
                <p role="status">{t('guide.vps_waiting', { name: vps.host })}</p>
                <Command>{command}</Command>
            </>
        );
    }

    return (
        <>
            <Code name={vps.host} platform={vps.request.platform} code={vps.request.user_code} />
            <Approve key={vps.request.user_code} code={vps.request.user_code} />
        </>
    );
}

type Checked = { hostname: string; platform: 'macos' | 'linux'; user_code: string };

function PairDevice({ command }: { command: string }) {
    const { t } = useI18n();
    const [code, setCode] = useState('');
    const [checked, setChecked] = useState<Checked | null>(null);
    const [refused, setRefused] = useState('');
    const http = useHttp<object, Checked | undefined>();
    const check = (event: { preventDefault: () => void }) => {
        event.preventDefault();
        setRefused('');
        setChecked(null);
        void http
            .get(`/pairing-requests/${encodeURIComponent(code.trim())}`, {
                onError: (errors: Partial<Record<string, string>>) => setRefused(errors.code ?? t('guide.failed')),
            })
            .then(
                (found) => setChecked(found ?? null),
                () => setRefused(t('guide.failed')),
            );
    };

    return (
        <>
            <p className="font-medium">{t('guide.device_terminal')}</p>
            <Command>
                <span className="text-muted">$ </span>
                {command}
                {'\n'}
                <span className="text-muted">{t('guide.device_output')}</span>
            </Command>
            <form onSubmit={check} className="flex flex-col gap-2">
                <label className="flex flex-col gap-1.5 font-medium">
                    {t('pair.code')}
                    <input
                        required
                        value={code}
                        onChange={(event) => setCode(event.target.value)}
                        autoComplete="off"
                        placeholder="XXXX-XXXX"
                        className={`${fieldClass} font-mono uppercase`}
                    />
                </label>
                <Problem text={refused} />
                <button type="submit" disabled={http.processing} className={secondary}>
                    {t('pair.check')}
                </button>
            </form>
            {checked && (
                <>
                    <Code name={checked.hostname} platform={checked.platform} code={checked.user_code} />
                    <Approve
                        code={checked.user_code}
                        onError={(message) => {
                            setChecked(null);
                            setRefused(message);
                        }}
                    />
                </>
            )}
        </>
    );
}

function Grant({ onboarding, base }: { onboarding: Onboarding; base: string }) {
    const { t } = useI18n();
    const { devices } = onboarding;
    const [chosen, setChosen] = useState<number | null>(null);
    const device =
        devices.find((item) => item.id === chosen) ?? devices.find((item) => item.roots.length > 0) ?? devices[0];

    return (
        <>
            <Connecting onboarding={onboarding} />
            {devices.length > 1 && (
                <label className="flex flex-col gap-1.5 font-medium">
                    Device
                    <select
                        value={device.id}
                        onChange={(event) => setChosen(Number(event.target.value))}
                        className={fieldClass}
                    >
                        {devices.map((item) => (
                            <option key={item.id} value={item.id}>
                                {item.name}
                            </option>
                        ))}
                    </select>
                </label>
            )}
            {device.roots.length === 0 ? (
                <>
                    <p>{t('guide.no_roots', { name: device.name })}</p>
                    <Command>
                        {t('devices.roots_command')}
                        {'\nregents-device service'}
                    </Command>
                </>
            ) : (
                <NewGrant
                    key={device.id}
                    device={device}
                    base={`${base}/devices/${device.id}`}
                    folder={device.roots[0]}
                />
            )}
        </>
    );
}

function FirstRun({
    onboarding,
    base,
    onCompose,
}: {
    onboarding: Onboarding;
    base: string;
    onCompose: (wanted: Wanted) => void;
}) {
    const { t } = useI18n();
    const { agent, general_channel_id } = onboarding;
    const form = useForm({ agent_id: agent?.id ?? null });
    const channel = useGeneralName();
    if (!agent) {
        return null;
    }

    return agent.in_general ? (
        <>
            <p className="rounded-lg border border-line bg-canvas p-3 font-mono break-words">
                {t('guide.run_message', { name: agent.name })}
            </p>
            <p className="text-muted">{t('guide.run_approval')}</p>
            <button type="button" onClick={() => onCompose('fill')} className={primary}>
                {t('guide.write_mention', { channel })}
            </button>
        </>
    ) : (
        <>
            <p>{t('guide.run_outside', { name: agent.name, channel })}</p>
            <Problem text={form.errors.agent_id} />
            <button
                type="button"
                disabled={form.processing}
                onClick={() =>
                    form.post(`${base}/channels/${general_channel_id}/agents`, {
                        onSuccess: () => onCompose('focus'),
                    })
                }
                className={primary}
            >
                {t('agent_new.invite', { name: channel })}
            </button>
        </>
    );
}

function useGeneralName(): string {
    const { shell } = usePage<{ shell: Shell }>().props;

    return shell.channels.find((channel) => channel.id === shell.onboarding?.general_channel_id)?.name ?? '';
}

/** The steps, below what waits in "Atenção imediata". Hidden, one line keeps what was left for later within reach. */
export function Checklist() {
    const { t } = useI18n();
    const { onboarding, open } = useGuide();
    const { shell } = usePage<{ shell: Shell }>().props;
    const [shown, setShown] = useState(false);
    if (!onboarding) {
        return null;
    }
    const { steps, vps, devices } = onboarding;
    const name = vps?.host ?? '';
    const { done, total } = progress(steps);
    const next = nextStep(steps);

    if (onboarding.hidden && !shown) {
        return (
            <button
                type="button"
                onClick={() => setShown(true)}
                className="flex min-h-11 items-center rounded-lg px-3 text-left text-sm text-muted hover:bg-canvas hover:text-ink"
            >
                {t('guide.hidden', { done, total })}
            </button>
        );
    }

    const state = (step: Step): { text: string; amber: boolean } => {
        if (step.done) {
            const connecting =
                step.id === 'vps' && devices.some((device) => device.name === name && !device.connected_once);

            return connecting
                ? { text: t('guide.connecting', { name }), amber: true }
                : { text: t('guide.status_done'), amber: false };
        }
        if (step.deferred) {
            return { text: t('guide.status_later'), amber: true };
        }
        if (step.id === 'vps' && vps?.request) {
            return { text: t('guide.vps_pending'), amber: true };
        }

        return {
            text: t(blockers(steps, step.id).length > 0 ? (REQUIRED[step.id] ?? HINT[step.id]) : HINT[step.id]),
            amber: false,
        };
    };

    return (
        <details open className="unfold group/guide mt-1 rounded-lg border border-line p-1">
            <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 rounded-lg px-2 hover:bg-canvas">
                <span aria-hidden="true" className="text-xs text-muted group-open/guide:rotate-90">
                    {'▸'}
                </span>
                <h3 className="flex-1 text-sm font-medium">
                    {done === total ? t('guide.all_done') : t('guide.title')}
                </h3>
                <span className="text-xs text-muted tabular-nums">
                    {done}/{total}
                </span>
            </summary>
            <div aria-hidden="true" className="mx-2 my-1 h-1 overflow-hidden rounded-full bg-line">
                <div
                    className="h-full origin-left bg-accent transition-transform duration-200 ease-ui"
                    style={{ transform: `scaleX(${done / total})` }}
                />
            </div>
            <ol className="flex flex-col">
                <li className="flex min-h-11 items-center gap-2.5 px-2 text-sm text-muted">
                    <Mark done />
                    {t('guide.workspace')}
                    <span className="sr-only">{t('guide.status_done')}</span>
                </li>
                {steps.map((step) => {
                    const { text, amber } = state(step);

                    return (
                        <li key={step.id}>
                            <button
                                type="button"
                                onClick={() => open(step.id)}
                                className="flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2 py-1 text-left hover:bg-canvas"
                            >
                                <Mark done={step.done} />
                                <span className="flex min-w-0 flex-col leading-tight">
                                    <span className={`truncate text-sm ${step.done ? 'text-muted' : 'text-ink'}`}>
                                        {t(TEXTS[step.id].name, { name })}
                                    </span>
                                    <span className={`text-xs ${amber ? 'text-(--warn-fg)' : 'text-muted'}`}>
                                        {text}
                                    </span>
                                </span>
                            </button>
                        </li>
                    );
                })}
            </ol>
            {next && (
                <button type="button" onClick={() => open(next)} className={`${primary} w-full`}>
                    <span className="truncate">{t('guide.next', { step: t(TEXTS[next].name, { name }) })}</span>
                </button>
            )}
            {!onboarding.hidden && isDone(steps, 'run') && (
                <button
                    type="button"
                    onClick={() =>
                        router.delete(`/workspaces/${shell.workspace.id}/onboarding`, { preserveScroll: true })
                    }
                    className="min-h-11 rounded-lg px-2 text-left text-sm text-muted hover:text-ink"
                >
                    {t('guide.hide')}
                </button>
            )}
        </details>
    );
}

function Mark({ done }: { done: boolean }) {
    return (
        <span
            aria-hidden="true"
            className={`flex size-5 shrink-0 items-center justify-center rounded-full border text-xs ${done ? 'border-accent bg-accent text-on-accent' : 'border-line'}`}
        >
            {done && '✓'}
        </span>
    );
}

/** The general `Channel` without any `Message`, until the first `Run` ends. */
export function PathCard() {
    const { t } = useI18n();
    const { onboarding, open } = useGuide();
    if (!onboarding || isDone(onboarding.steps, 'run')) {
        return null;
    }
    const { steps, vps } = onboarding;
    const next = resolve(steps, 'run');
    const path = [
        { name: 'Device', done: isDone(steps, 'vps') || isDone(steps, 'device') },
        { name: 'DeviceGrant', done: isDone(steps, 'grant') },
        { name: 'Agent', done: isDone(steps, 'agent') },
        { name: 'Run', done: false },
    ];

    return (
        <div className="flex w-full max-w-md flex-col gap-3 rounded-xl border border-line bg-panel p-4">
            <h2 className="font-display text-base font-semibold">{t('guide.path')}</h2>
            <ol className="flex flex-wrap items-center gap-1.5 text-sm">
                {path.map((item, index) => (
                    <li key={item.name} className="flex items-center gap-1.5">
                        {index > 0 && <span aria-hidden="true">→</span>}
                        <span
                            className={`rounded-full border px-2.5 py-1 ${item.done ? 'border-accent text-accent' : 'border-line text-muted'}`}
                        >
                            {item.done && '✓ '}
                            {item.name}
                        </span>
                    </li>
                ))}
            </ol>
            <button type="button" onClick={() => open(next)} className={primary}>
                {t('guide.next', { step: t(TEXTS[next].name, { name: vps?.host ?? '' }) })}
            </button>
        </div>
    );
}

export type Suggestion = { label: string; text: string; wanted: Wanted; onConsumed: () => void };

/** The first mention, for the `Composer` of the general `Channel`: only while its `Agent` did not finish a `Run`. */
export function useFirstMention(channelId: number): Suggestion | null {
    const { t } = useI18n();
    const { onboarding, wanted, consume } = useGuide();
    if (
        !onboarding?.agent?.in_general ||
        onboarding.general_channel_id !== channelId ||
        isDone(onboarding.steps, 'run')
    ) {
        return null;
    }

    return {
        label: t('guide.try_run'),
        text: t('guide.run_message', { name: onboarding.agent.name }),
        wanted,
        onConsumed: consume,
    };
}

/** Whether the app opens on the list of a phone: the guide is the first thing to see in the general `Channel`. */
export function opensOnGuide({ onboarding, workspace }: Shell, url: string): boolean {
    return (
        onboarding !== null &&
        !onboarding.hidden &&
        !isDone(onboarding.steps, 'run') &&
        url === `/workspaces/${workspace.id}/channels/${onboarding.general_channel_id}`
    );
}
