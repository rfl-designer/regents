import type { AutonomyLevel } from '@/types/agents';
import type { BudgetUsage } from '@/types/budgets';

export type DeviceState = 'online' | 'offline' | 'revoked';

export type CliInventory = { installed: boolean; version: string | null; logged_in: boolean };

export type Inventory = {
    claude: CliInventory;
    codex: CliInventory;
    agy: CliInventory;
    /** The names of the `DeviceMcpServer`s, absent when the `Device` declares none. */
    mcp_servers?: string[];
};

export type GrantAgent = { id: number; name: string; autonomy: AutonomyLevel };

export type GrantCard = {
    id: number;
    folders: string[];
    autonomy_cap: AutonomyLevel;
    approvals_locked: boolean;
    run_cap: number | null;
    budget: BudgetUsage | null;
    agents: GrantAgent[];
};

export type DeviceCard = {
    id: number;
    name: string;
    platform: 'macos' | 'linux';
    state: DeviceState;
    outdated: boolean;
    daemon_version: string | null;
    last_connected_at: string | null;
    inventory: Inventory | null;
    roots: string[];
    grants: GrantCard[];
};
