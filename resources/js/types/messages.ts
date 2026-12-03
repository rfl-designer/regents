export type MessagePayload = {
    id: number;
    channel_id: number;
    sequence: number;
    author: { member_id: number; name: string };
    body: string;
    client_id: string;
    created_at: string;
};

/** A `Message` the server hasn't confirmed yet. */
export type PendingMessage = { client_id: string; body: string; failed: boolean };
