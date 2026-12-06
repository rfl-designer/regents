export type RunStatus = 'queued' | 'running' | 'completed' | 'failed' | 'interrupted' | 'stopped';
export type WaitReason = 'agent_busy' | 'device_offline' | 'root_busy';
export type RunCause = 'member' | 'device_away' | 'process_lost';

export type RunTokens = { input: number; cache_write: number; cache_read: number; output: number };

/** The `run.updated` event of the stream, and the `run` of a `Message` of an `Agent`. */
export type RunPayload = {
    id: number;
    message_id: number;
    channel_id: number;
    agent_id: number;
    status: RunStatus;
    wait_reason: WaitReason | null;
    stopping: boolean;
    cause: RunCause | null;
    error: string | null;
    /** Only in a terminal status. */
    tokens: RunTokens | null;
    triggered_at: string;
    started_at: string | null;
};
