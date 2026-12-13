import { formatDate, formatNumber, type Key, type Locale, type Translate } from '@/lib/i18n';
import type { AuditAction, AuditFilters, AuditRow, AuditSubject } from '@/types/audit';

/** The types of the filter, in the order of the list. */
export const AUDIT_SUBJECTS: AuditSubject[] = [
    'agent',
    'agent_budget',
    'agent_secret',
    'channel_root',
    'device',
    'device_grant',
    'device_grant_budget',
    'invitation',
    'mcp_server',
    'member',
    'message',
    'routine',
];

const SUBJECTS: Record<AuditSubject, Key> = {
    agent: 'audit.subject.agent',
    agent_budget: 'audit.subject.agent_budget',
    agent_secret: 'audit.subject.agent_secret',
    channel_root: 'audit.subject.channel_root',
    device: 'audit.subject.device',
    device_grant: 'audit.subject.device_grant',
    device_grant_budget: 'audit.subject.device_grant_budget',
    invitation: 'audit.subject.invitation',
    mcp_server: 'audit.subject.mcp_server',
    member: 'audit.subject.member',
    message: 'audit.subject.message',
    routine: 'audit.subject.routine',
};

const ACTIONS: Record<AuditAction, Key> = {
    created: 'audit.action.created',
    updated: 'audit.action.updated',
    removed: 'audit.action.removed',
    revoked: 'audit.action.revoked',
    paired: 'audit.action.paired',
    paused: 'audit.action.paused',
    resumed: 'audit.action.resumed',
    archived: 'audit.action.archived',
    risk_changed: 'audit.action.risk_changed',
    credential_changed: 'audit.action.credential_changed',
    value_changed: 'audit.action.value_changed',
};

/** A `Map`, not an object: a field named like a property of `Object.prototype` must not find a key. */
const FIELDS = new Map<string, Key>([
    ['name', 'audit.field.name'],
    ['description', 'audit.field.description'],
    ['instructions', 'audit.field.instructions'],
    ['cli', 'audit.field.cli'],
    ['model', 'audit.field.model'],
    ['root', 'audit.field.root'],
    ['autonomy', 'audit.field.autonomy'],
    ['kit', 'audit.field.kit'],
    ['folders', 'audit.field.folders'],
    ['autonomy_cap', 'audit.field.autonomy_cap'],
    ['approvals_locked', 'audit.field.approvals_locked'],
    ['run_cap', 'audit.field.run_cap'],
    ['revoked', 'audit.field.revoked'],
    ['budget_tokens', 'audit.field.budget_tokens'],
    ['budget_window', 'audit.field.budget_window'],
    ['url', 'audit.field.url'],
    ['credential', 'audit.field.credential'],
    ['tool', 'audit.field.tool'],
    ['risk', 'audit.field.risk'],
    ['mcp_servers', 'audit.field.mcp_servers'],
    ['device_mcp', 'audit.field.device_mcp'],
    ['archived', 'audit.field.archived'],
    ['state', 'audit.field.state'],
    ['role', 'audit.field.role'],
    ['removed', 'audit.field.removed'],
    ['instruction', 'audit.field.instruction'],
    ['agent', 'audit.field.agent'],
    ['channel', 'audit.field.channel'],
    ['cron', 'audit.field.cron'],
    ['paused', 'audit.field.paused'],
    ['pause_reason', 'audit.field.pause_reason'],
    ['sent_at', 'audit.field.sent_at'],
    ['folder', 'audit.field.folder'],
    ['device', 'audit.field.device'],
]);

/** In place of what the server keeps from who does not read the conversation. */
const HIDDEN = 'regents:hidden';

/** The words the server sends for a choice: a value that is not in this map reads as it is. */
const VALUES = new Map<string, Key>([
    ['supervised', 'audit.value.supervised'],
    ['edits_allowed', 'audit.value.edits_allowed'],
    ['autonomous', 'audit.value.autonomous'],
    ['daily', 'audit.value.daily'],
    ['weekly', 'audit.value.weekly'],
    ['monthly', 'audit.value.monthly'],
    ['owner', 'audit.value.owner'],
    ['admin', 'audit.value.admin'],
    ['member', 'audit.value.member'],
    ['online', 'audit.value.online'],
    ['offline', 'audit.value.offline'],
    ['revoked', 'audit.value.revoked'],
    ['allowed', 'audit.value.allowed'],
    ['approval', 'audit.value.approval'],
    ['blocked', 'audit.value.blocked'],
    [HIDDEN, 'audit.value.hidden'],
]);

/** The fields a person writes: a text equal to a word of `VALUES` stays as written. */
const FREE_TEXT = new Set(['description', 'instructions']);

/** A text longer than this reads cut, with "ver tudo". */
export const CUT_AT = 160;

/**
 * A field the event wrote. `before` and `after` are `undefined` when that side of the event has no such field: a
 * `created` event has no `before`, a `removed` one has no `after`.
 */
export type Change = { field: string; before?: unknown; after?: unknown };

/** Stands in for the name while the sentence is built, so the name can be cut out of it. */
const NAME_MARK = '\uE000';

const nameOf = (t: Translate, row: AuditRow) =>
    row.subject_name === HIDDEN ? t('audit.value.hidden') : row.subject_name;

/** The sentence of a row in words: "Ana editou Agent nora". The author and the name come from the row. */
export function auditSentence(t: Translate, row: AuditRow, name = nameOf(t, row), withVia = true): string {
    // A `Message` has no name: the row carries the name of its author.
    if (row.subject_type === 'message' && row.action === 'removed') {
        return t('audit.sentence_message_removed', { author: row.author, name });
    }

    const sentence = t('audit.sentence', {
        author: row.author,
        action: t(ACTIONS[row.action]),
        subject: t(SUBJECTS[row.subject_type]),
        name,
    });

    const via = auditVia(t, row);

    return withVia && via ? `${sentence} ${via}` : sentence;
}

/** "por meio de @maestro · @bela" when the `Maestro` acted for the author, otherwise null. */
export function auditVia(t: Translate, row: AuditRow): string | null {
    return row.via.length > 0 ? t('audit.via', { via: row.via.map((name) => `@${name}`).join(' · ') }) : null;
}

/** The sentence around its name: the text before the name and the text after it, so the name can be a link. */
export function auditSentenceParts(t: Translate, row: AuditRow): { before: string; after: string } {
    const [before, after = ''] = auditSentence(t, row, NAME_MARK, false).split(NAME_MARK);

    return { before, after };
}

/** The flag that an action turns: its sentence already says it. */
const FLAGS: Partial<Record<AuditAction, string>> = {
    archived: 'archived',
    paused: 'paused',
    resumed: 'paused',
    removed: 'removed',
    revoked: 'revoked',
};

/** What the sentence of the row already says: the name, the flag of its action, a flag that nobody turned on, and an empty field. */
function repeats(row: AuditRow, { field, before, after }: Change): boolean {
    if (FLAGS[row.action] === field) {
        return true;
    }
    const same = before === undefined || after === undefined || before === after;
    const value = before ?? after;
    // Every hidden value has the same mark: only the name is the one that the sentence says.
    if (value === HIDDEN) {
        return field === 'name' && (before === undefined || after === undefined);
    }

    // An empty text, such as the root of the `Maestro` before it has a `Device`, says nothing.
    return (
        same &&
        ((value ?? false) === false || value === '' || String(value).toLowerCase() === row.subject_name.toLowerCase())
    );
}

/** The fields of the event that its sentence does not say, each with its values before and after. */
export function auditChanges(row: AuditRow): Change[] {
    const before = fieldsOf(row.before);
    const after = fieldsOf(row.after);
    const names = new Set([...Object.keys(before), ...Object.keys(after)]);

    return [...names]
        .map((field) => ({ field, before: before[field], after: after[field] }))
        .filter((change) => !repeats(row, change));
}

/** One change in words: "Teto de tokens: 50.000 → 200.000". A value that is the same on both sides shows once. */
export function auditChangeText(t: Translate, locale: Locale, change: Change, timeZone = 'UTC'): string {
    const field = fieldLabel(t, change.field);
    const { before, after } = change;
    if (before === undefined || after === undefined || JSON.stringify(before) === JSON.stringify(after)) {
        const shown = before === undefined ? after : before;

        return t('audit.change_one', { field, value: valueText(t, locale, change.field, shown, timeZone) });
    }

    return t('audit.change_both', {
        field,
        before: valueText(t, locale, change.field, before, timeZone),
        after: valueText(t, locale, change.field, after, timeZone),
    });
}

/** The lines of one change: the two values on one line when they fit, else one line for each. Instructions always get two, to be copied. */
export function auditChangeTexts(t: Translate, locale: Locale, change: Change, timeZone = 'UTC'): string[] {
    const whole = auditChangeText(t, locale, change, timeZone);
    const { before, after } = change;
    const split = change.field === 'instructions' || (cutText(whole).cut && before !== after);
    if (!split || before === undefined || after === undefined) {
        return [whole];
    }
    const field = fieldLabel(t, change.field);

    return [
        t('audit.change_before', { field, value: valueText(t, locale, change.field, before, timeZone) }),
        t('audit.change_after', { field, value: valueText(t, locale, change.field, after, timeZone) }),
    ];
}

/** A value in words for the language: booleans, choices, counts, lists. A field with no name shows as its key. */
export function valueText(t: Translate, locale: Locale, field: string, value: unknown, timeZone = 'UTC'): string {
    if (value === null || value === undefined) {
        return '—';
    }
    if (typeof value === 'boolean') {
        return t(value ? 'audit.yes' : 'audit.no');
    }
    if (typeof value === 'number') {
        return field === 'budget_tokens' ? t('audit.tokens', { count: value }) : formatNumber(locale, value);
    }
    if (typeof value === 'string') {
        if (field === 'sent_at') {
            return formatDate(locale, value, { dateStyle: 'short', timeStyle: 'short', timeZone });
        }
        const key = FREE_TEXT.has(field) ? undefined : VALUES.get(value);

        return key ? t(key) : value;
    }
    if (Array.isArray(value)) {
        return value.map((item) => valueText(t, locale, field, item)).join(', ');
    }
    if (typeof value === 'object') {
        return Object.entries(value)
            .map(([key, item]) => `${key}: ${valueText(t, locale, field, item)}`)
            .join(', ');
    }

    return JSON.stringify(value) ?? '';
}

/** The text at `limit` characters, with whether it was cut. The cut takes the middle: the end of a path is its news. */
export function cutText(text: string, limit = CUT_AT): { short: string; cut: boolean } {
    const characters = Array.from(text);
    if (characters.length <= limit) {
        return { short: text, cut: false };
    }
    const half = Math.floor((limit - 1) / 2);

    return { short: `${characters.slice(0, half).join('')}…${characters.slice(-half).join('')}`, cut: true };
}

/** The name of a type in the language, for the filter and the sentence. */
export function auditSubjectLabel(t: Translate, subject: AuditSubject): string {
    return t(SUBJECTS[subject]);
}

/** The query string of the "Auditoria" for these filters and this page; the first page has no `page`. */
export function auditQuery(filters: AuditFilters, page: number): string {
    const query = new URLSearchParams();
    if (filters.subject) query.set('subject', filters.subject);
    if (filters.author) query.set('author', String(filters.author));
    if (filters.after) query.set('after', filters.after);
    if (filters.before) query.set('before', filters.before);
    if (page > 1) query.set('page', String(page));
    const text = query.toString();

    return text ? `?${text}` : '';
}

function fieldLabel(t: Translate, field: string): string {
    const key = FIELDS.get(field);

    return key ? t(key) : field;
}

function fieldsOf(json: Record<string, unknown> | null): Record<string, unknown> {
    return json ?? {};
}
