import type { ChannelVisibility } from '@/types/shell';

export type WikiEntry = {
    id: number;
    title: string;
    summary: string;
    channel_id: number | null;
    channel_name: string | null;
    revision: number;
};

export type WikiScope = { id: number; name: string; visibility: ChannelVisibility };

export type WikiPage = {
    id: number;
    title: string;
    summary: string;
    content: string;
    revision: number;
    channel_id: number | null;
    channel_name: string | null;
    updated_at: string;
};

export type WikiRevision = {
    revision: number;
    title: string;
    summary: string;
    author: string | null;
    by_agent: boolean;
    created_at: string;
};

export type WikiUpdate = {
    id: number;
    channel_id: number | null;
    title: string;
    summary: string;
    revision: number;
    deleted: boolean;
};

export const WHEN = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
