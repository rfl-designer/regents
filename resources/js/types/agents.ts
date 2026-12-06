import type { DeviceState } from '@/types/devices';

export type AgentShape = 'square' | 'wide' | 'tall' | 'hexagon' | 'screen' | 'shield' | 'diamond';
export type AgentColor = 'pink' | 'lilac' | 'indigo' | 'mint' | 'lime' | 'orchid';
export type AgentEyes = 'grain' | 'bean' | 'pill' | 'moon' | 'pixel' | 'cyclops';

export type Kit = { shape: AgentShape; color: AgentColor; eyes: AgentEyes };

export type AgentActivity = 'idle' | 'running' | 'queued';

export type AgentItem = {
    id: number;
    name: string;
    cli: 'claude';
    kit: Kit;
    paused: boolean;
    activity: AgentActivity;
    device: { id: number; name: string; state: DeviceState };
    root_name: string;
};

/** The `agent.updated` event of the stream. */
export type AgentUpdate = { id: number; paused: boolean; activity: AgentActivity };
