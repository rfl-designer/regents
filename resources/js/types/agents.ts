import type { Cli } from '@/lib/clis';
import type { DeviceState } from '@/types/devices';

export type AgentShape = 'square' | 'wide' | 'tall' | 'hexagon' | 'screen' | 'shield' | 'diamond';
export type AgentColor = 'pink' | 'lilac' | 'indigo' | 'mint' | 'lime' | 'orchid';
export type AgentEyes = 'grain' | 'bean' | 'pill' | 'moon' | 'pixel' | 'cyclops';

export type AutonomyLevel = 'supervised' | 'edits_allowed' | 'autonomous';

export type Kit = { shape: AgentShape; color: AgentColor; eyes: AgentEyes };

export type AgentActivity = 'idle' | 'running' | 'queued' | 'awaiting_approval';

export type AgentItem = {
    id: number;
    name: string;
    cli: Cli;
    kit: Kit;
    paused: boolean;
    activity: AgentActivity;
    device: { id: number; name: string; state: DeviceState };
    root_name: string;
    /** The `DirectMessage` of this `Member` with the `Agent`, from its opening, with or without a `Message`. */
    direct_message_id: number | null;
};

/** An `Agent` of the open `Channel`, in `conversation.agents`. */
export type ChannelAgent = {
    id: number;
    name: string;
    description: string | null;
    cli: Cli;
    kit: Kit;
    paused: boolean;
    activity: AgentActivity;
    /** A `Run` of the `Agent` in this `Channel` is `queued` or `running`. */
    has_active_run: boolean;
    device: { name: string; state: DeviceState };
    owner_name: string;
};

/** An active `Agent` of the `Workspace` outside the open `Channel`, in `conversation.addable_agents`. */
export type AddableAgent = {
    id: number;
    name: string;
    cli: Cli;
    kit: Kit;
    device_name: string;
    owner_name: string;
};

/** The `agent.updated` event of the stream. */
export type AgentUpdate = {
    id: number;
    name: string;
    kit: Kit;
    paused: boolean;
    activity: AgentActivity;
};
