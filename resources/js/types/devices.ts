export type DeviceState = 'online' | 'offline' | 'revoked';

export type Inventory = { claude: { installed: boolean; version: string | null; logged_in: boolean } };

export type GrantCard = { id: number; folders: string[]; agents: { id: number; name: string }[] };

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
