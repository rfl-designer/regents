export type AuditSubject =
    | 'agent'
    | 'agent_budget'
    | 'agent_secret'
    | 'channel_root'
    | 'device'
    | 'device_grant'
    | 'device_grant_budget'
    | 'invitation'
    | 'mcp_server'
    | 'member'
    | 'message'
    | 'routine';

export type AuditAction =
    | 'created'
    | 'updated'
    | 'removed'
    | 'revoked'
    | 'paired'
    | 'paused'
    | 'resumed'
    | 'archived'
    | 'risk_changed'
    | 'credential_changed'
    | 'value_changed';

/** An `AuditEvent` as the pages send it: the names are the copies written with it, the values are its `before` and `after`. */
export type AuditRow = {
    id: number;
    author: string;
    subject_type: AuditSubject;
    subject_name: string;
    action: AuditAction;
    before: Record<string, unknown> | null;
    after: Record<string, unknown> | null;
    /** "Por meio de": the agents the change came through, empty for a change of the screen. */
    via: string[];
    created_at: string;
    /** The page of the subject, when it still exists and the reader opens it; `null` otherwise. */
    href: string | null;
};

export type AuditPage = { rows: AuditRow[]; has_more: boolean };

export type AuditAuthor = { id: number; name: string };

/** The filters of the "Auditoria", as the page reads them back from the URL. */
export type AuditFilters = {
    subject: AuditSubject | null;
    author: number | null;
    after: string | null;
    before: string | null;
};
