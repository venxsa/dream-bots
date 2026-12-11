#![allow(dead_code)]

pub const PROTOCOL_VERSION: i32 = 769;

pub mod handshaking_sb {
    pub const SET_PROTOCOL: i32 = 0x00;
}

pub mod login_cb {
    pub const DISCONNECT: i32 = 0x00;
    pub const ENCRYPTION_BEGIN: i32 = 0x01;
    pub const SUCCESS: i32 = 0x02;
    pub const COMPRESS: i32 = 0x03;
    pub const LOGIN_PLUGIN_REQUEST: i32 = 0x04;
}

pub mod login_sb {
    pub const LOGIN_START: i32 = 0x00;
    pub const LOGIN_PLUGIN_RESPONSE: i32 = 0x02;
    pub const LOGIN_ACKNOWLEDGED: i32 = 0x03;
}

pub mod config_cb {
    pub const DISCONNECT: i32 = 0x02;
    pub const FINISH_CONFIGURATION: i32 = 0x03;
    pub const KEEP_ALIVE: i32 = 0x04;
    pub const PING: i32 = 0x05;
    pub const REGISTRY_DATA: i32 = 0x07;
    pub const SELECT_KNOWN_PACKS: i32 = 0x0E;
}

pub mod config_sb {
    pub const SETTINGS: i32 = 0x00;
    pub const CUSTOM_PAYLOAD: i32 = 0x02;
    pub const FINISH_CONFIGURATION: i32 = 0x03;
    pub const KEEP_ALIVE: i32 = 0x04;
    pub const PONG: i32 = 0x05;
    pub const SELECT_KNOWN_PACKS: i32 = 0x07;
}

pub mod play_cb {
    pub const BLOCK_CHANGE: i32 = 0x09;
    pub const CHUNK_BATCH_FINISHED: i32 = 0x0C;
    pub const CHUNK_BATCH_START: i32 = 0x0D;
    pub const KICK_DISCONNECT: i32 = 0x1D;
    pub const PROFILELESS_CHAT: i32 = 0x1E;
    pub const UNLOAD_CHUNK: i32 = 0x22;
    pub const KEEP_ALIVE: i32 = 0x27;
    pub const MAP_CHUNK: i32 = 0x28;
    pub const LOGIN: i32 = 0x2C;
    pub const PING: i32 = 0x37;
    pub const PLAYER_CHAT: i32 = 0x3B;
    pub const PLAYER_INFO: i32 = 0x40;
    pub const POSITION: i32 = 0x42;
    pub const RESPAWN: i32 = 0x4C;
    pub const MULTI_BLOCK_CHANGE: i32 = 0x4E;
    pub const UPDATE_HEALTH: i32 = 0x62;
    pub const START_CONFIGURATION: i32 = 0x70;
    pub const SYSTEM_CHAT: i32 = 0x73;
}

pub mod play_sb {
    pub const TELEPORT_CONFIRM: i32 = 0x00;
    pub const CHAT_COMMAND: i32 = 0x05;
    pub const CHAT_MESSAGE: i32 = 0x07;
    pub const CHUNK_BATCH_RECEIVED: i32 = 0x09;
    pub const CLIENT_COMMAND: i32 = 0x0A;
    pub const TICK_END: i32 = 0x0B;
    pub const CONFIGURATION_ACKNOWLEDGED: i32 = 0x0E;
    pub const KEEP_ALIVE: i32 = 0x1A;
    pub const POSITION: i32 = 0x1C;
    pub const POSITION_LOOK: i32 = 0x1D;
    pub const LOOK: i32 = 0x1E;
    pub const FLYING: i32 = 0x1F;
    pub const PLAYER_LOADED: i32 = 0x2A;
    pub const PONG: i32 = 0x2B;
}
