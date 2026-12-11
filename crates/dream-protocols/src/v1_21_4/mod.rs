pub mod blocks;
pub mod chunk;
pub mod packets;

use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};
use anyhow::{bail, Result};
use tokio::net::{
    tcp::{OwnedReadHalf, OwnedWriteHalf},
    TcpStream,
};

use crate::{
    codec::{decode_position, read_packet, read_string, read_varint, write_packet, write_string, write_varint},
    read_bool, read_bytes, read_f32, read_f64, read_i32, read_i64, read_u8, read_varlong, ServerEvent,
};
use packets::{config_cb, config_sb, handshaking_sb, login_cb, login_sb, play_cb, play_sb, PROTOCOL_VERSION};

pub struct Reader1_21_4 {
    stream: OwnedReadHalf,
    compression: Option<i32>,
    dimensions: Vec<(i32, i32)>,
    num_sections: usize,
    players: HashMap<[u8; 16], String>,
}

pub struct Writer1_21_4 {
    stream: OwnedWriteHalf,
    compression: Option<i32>,
}

fn offline_uuid(username: &str) -> [u8; 16] {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for &b in b"OfflinePlayer:".iter().chain(username.as_bytes()) {
        h1 = (h1 ^ b as u64).wrapping_mul(0x100000001b3);
        h2 = (h2 ^ (b as u64).wrapping_add(17)).wrapping_mul(0x100000001b3);
    }
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&h1.to_be_bytes());
    out[8..].copy_from_slice(&h2.to_be_bytes());
    out[6] = (out[6] & 0x0F) | 0x30;
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

pub async fn connect(addr: &str, username: &str) -> Result<(Reader1_21_4, Writer1_21_4)> {
    let stream = TcpStream::connect(addr).await?;
    stream.set_nodelay(true)?;
    let (read_half, write_half) = stream.into_split();

    let mut reader = Reader1_21_4 {
        stream: read_half,
        compression: None,
        dimensions: Vec::new(),
        num_sections: 24,
        players: HashMap::new(),
    };
    let mut writer = Writer1_21_4 {
        stream: write_half,
        compression: None,
    };

    let (host, port) = match addr.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(25565)),
        None => (addr, 25565),
    };

    let mut hs = Vec::new();
    write_varint(PROTOCOL_VERSION, &mut hs);
    write_string(host, &mut hs);
    hs.extend_from_slice(&port.to_be_bytes());
    write_varint(2, &mut hs);
    write_packet(&mut writer.stream, handshaking_sb::SET_PROTOCOL, &hs, None).await?;

    let mut ls = Vec::new();
    write_string(username, &mut ls);
    ls.extend_from_slice(&offline_uuid(username));
    write_packet(&mut writer.stream, login_sb::LOGIN_START, &ls, None).await?;

    loop {
        let (id, payload) = read_packet(&mut reader.stream, reader.compression).await?;
        let mut s = payload.as_slice();
        match id {
            login_cb::DISCONNECT => bail!("login disconnect: {}", read_string(&mut s)?),
            login_cb::ENCRYPTION_BEGIN => bail!("online-mode servers are not supported"),
            login_cb::COMPRESS => {
                let threshold = read_varint(&mut s)?;
                let comp = (threshold >= 0).then_some(threshold);
                reader.compression = comp;
                writer.compression = comp;
            }
            login_cb::LOGIN_PLUGIN_REQUEST => {
                let msg_id = read_varint(&mut s)?;
                let mut resp = Vec::new();
                write_varint(msg_id, &mut resp);
                resp.push(0);
                write_packet(&mut writer.stream, login_sb::LOGIN_PLUGIN_RESPONSE, &resp, writer.compression).await?;
            }
            login_cb::SUCCESS => {
                write_packet(&mut writer.stream, login_sb::LOGIN_ACKNOWLEDGED, &[], writer.compression).await?;
                break;
            }
            _ => {}
        }
    }

    run_configuration(&mut reader, &mut writer).await?;
    Ok((reader, writer))
}

async fn run_configuration(reader: &mut Reader1_21_4, writer: &mut Writer1_21_4) -> Result<()> {
    let mut settings = Vec::new();
    write_string("en_us", &mut settings);
    settings.push(4);
    write_varint(0, &mut settings);
    settings.push(1);
    settings.push(0x7F);
    write_varint(1, &mut settings);
    settings.push(0);
    settings.push(1);
    write_varint(2, &mut settings);
    write_packet(&mut writer.stream, config_sb::SETTINGS, &settings, writer.compression).await?;

    let mut brand = Vec::new();
    write_string("minecraft:brand", &mut brand);
    write_string("dream-bots", &mut brand);
    write_packet(&mut writer.stream, config_sb::CUSTOM_PAYLOAD, &brand, writer.compression).await?;

    loop {
        let (id, payload) = read_packet(&mut reader.stream, reader.compression).await?;
        let mut s = payload.as_slice();
        match id {
            config_cb::DISCONNECT => {
                let reason = chunk::nbt_to_plain_text(&mut s).unwrap_or_else(|_| "disconnect".into());
                bail!("configuration disconnect: {reason}");
            }
            config_cb::KEEP_ALIVE => {
                let ka_id = read_i64(&mut s)?;
                write_packet(&mut writer.stream, config_sb::KEEP_ALIVE, &ka_id.to_be_bytes(), writer.compression).await?;
            }
            config_cb::PING => {
                let ping_id = read_i32(&mut s)?;
                write_packet(&mut writer.stream, config_sb::PONG, &ping_id.to_be_bytes(), writer.compression).await?;
            }
            config_cb::SELECT_KNOWN_PACKS => {
                let mut empty = Vec::new();
                write_varint(0, &mut empty);
                write_packet(&mut writer.stream, config_sb::SELECT_KNOWN_PACKS, &empty, writer.compression).await?;
            }
            config_cb::REGISTRY_DATA => {
                let reg_id = read_string(&mut s)?;
                if reg_id == "minecraft:dimension_type" {
                    reader.dimensions.clear();
                    let count = usize::try_from(read_varint(&mut s)?)?;
                    for _ in 0..count {
                        let key = read_string(&mut s)?;
                        let bounds = if read_bool(&mut s)? {
                            chunk::parse_dimension_nbt(&mut s)?
                        } else if key.contains("nether") || key.contains("end") {
                            (0, 256)
                        } else {
                            (-64, 384)
                        };
                        reader.dimensions.push(bounds);
                    }
                }
            }
            config_cb::FINISH_CONFIGURATION => {
                write_packet(&mut writer.stream, config_sb::FINISH_CONFIGURATION, &[], writer.compression).await?;
                break;
            }
            _ => {}
        }
    }

    Ok(())
}

impl Reader1_21_4 {
    pub async fn reconfigure(&mut self, writer: &mut Writer1_21_4) -> Result<()> {
        write_packet(&mut writer.stream, play_sb::CONFIGURATION_ACKNOWLEDGED, &[], writer.compression).await?;
        run_configuration(self, writer).await
    }

    pub async fn into_next_event(mut self) -> Result<(ServerEvent, Self)> {
        let ev = self.read_play_event().await?;
        Ok((ev, self))
    }

    fn handle_player_info(&mut self, mut s: &[u8]) -> Result<()> {
        let action = read_u8(&mut s)?;
        let count = usize::try_from(read_varint(&mut s)?)?;
        for _ in 0..count {
            let uuid: [u8; 16] = read_bytes(&mut s, 16)?.try_into()?;
            if action & 0x01 != 0 {
                let name = read_string(&mut s)?;
                self.players.insert(uuid, name);
                let props = usize::try_from(read_varint(&mut s)?)?;
                for _ in 0..props {
                    let _ = read_string(&mut s)?;
                    let _ = read_string(&mut s)?;
                    if read_bool(&mut s)? {
                        let _ = read_string(&mut s)?;
                    }
                }
            }
            if action & 0x02 != 0 && read_bool(&mut s)? {
                read_bytes(&mut s, 24)?;
                let klen = usize::try_from(read_varint(&mut s)?)?;
                read_bytes(&mut s, klen)?;
                let slen = usize::try_from(read_varint(&mut s)?)?;
                read_bytes(&mut s, slen)?;
            }
            if action & 0x04 != 0 { let _ = read_varint(&mut s)?; }
            if action & 0x08 != 0 { let _ = read_bool(&mut s)?; }
            if action & 0x10 != 0 { let _ = read_varint(&mut s)?; }
            if action & 0x20 != 0 && read_bool(&mut s)? {
                chunk::skip_nbt(&mut s)?;
            }
            if action & 0x40 != 0 { let _ = read_varint(&mut s)?; }
            if action & 0x80 != 0 { let _ = read_bool(&mut s)?; }
        }
        Ok(())
    }

    async fn read_play_event(&mut self) -> Result<ServerEvent> {
        let (id, payload) = read_packet(&mut self.stream, self.compression).await?;
        let mut s = payload.as_slice();

        let ev = match id {
            play_cb::UPDATE_HEALTH => ServerEvent::Health(read_f32(&mut s)?),
            play_cb::KICK_DISCONNECT => {
                let reason = chunk::nbt_to_plain_text(&mut s).unwrap_or_else(|_| "kicked".into());
                ServerEvent::Disconnect(reason)
            }
            play_cb::SYSTEM_CHAT => {
                let text = chunk::nbt_to_plain_text(&mut s)?;
                let action_bar = read_bool(&mut s)?;
                if action_bar || text.is_empty() {
                    ServerEvent::Ignored
                } else {
                    ServerEvent::Chat { sender: None, text }
                }
            }
            play_cb::PROFILELESS_CHAT => {
                let text = chunk::nbt_to_plain_text(&mut s)?;
                if text.is_empty() {
                    ServerEvent::Ignored
                } else {
                    ServerEvent::Chat { sender: None, text }
                }
            }
            play_cb::PLAYER_CHAT => {
                let uuid: [u8; 16] = read_bytes(&mut s, 16)?.try_into()?;
                let _index = read_varint(&mut s)?;
                if read_bool(&mut s)? {
                    read_bytes(&mut s, 256)?;
                }
                let text = read_string(&mut s)?;
                ServerEvent::Chat {
                    sender: self.players.get(&uuid).cloned(),
                    text,
                }
            }
            play_cb::PLAYER_INFO => {
                let _ = self.handle_player_info(s);
                ServerEvent::Ignored
            }
            play_cb::KEEP_ALIVE => ServerEvent::KeepAlive(read_i64(&mut s)?),
            play_cb::PING => ServerEvent::Ping(read_i32(&mut s)?),
            play_cb::START_CONFIGURATION => ServerEvent::StartConfiguration,
            play_cb::CHUNK_BATCH_FINISHED => ServerEvent::ChunkBatchFinished,
            play_cb::LOGIN => {
                read_bytes(&mut s, 5)?; // entity_id + is_hardcore
                let world_count = usize::try_from(read_varint(&mut s)?)?;
                for _ in 0..world_count {
                    let _ = read_string(&mut s)?;
                }
                let _ = read_varint(&mut s)?;
                let _ = read_varint(&mut s)?;
                let _ = read_varint(&mut s)?;
                read_bytes(&mut s, 3)?;
                let dim_idx = usize::try_from(read_varint(&mut s)?)?;
                let (min_y, height) = self.dimensions.get(dim_idx).copied().unwrap_or((-64, 384));
                self.num_sections = (height / 16).max(0) as usize;
                ServerEvent::Login { dimension_min_y: min_y, dimension_height: height }
            }
            play_cb::RESPAWN => {
                let dim_idx = usize::try_from(read_varint(&mut s)?)?;
                let (min_y, height) = self.dimensions.get(dim_idx).copied().unwrap_or((-64, 384));
                self.num_sections = (height / 16).max(0) as usize;
                ServerEvent::Respawn { dimension_min_y: min_y, dimension_height: height }
            }
            play_cb::POSITION => {
                let teleport_id = read_varint(&mut s)?;
                let x = read_f64(&mut s)?;
                let y = read_f64(&mut s)?;
                let z = read_f64(&mut s)?;
                read_bytes(&mut s, 24)?; // dx, dy, dz
                let yaw = read_f32(&mut s)?;
                let pitch = read_f32(&mut s)?;
                let flags = read_i32(&mut s)?;
                ServerEvent::Position { teleport_id, x, y, z, yaw, pitch, flags }
            }
            play_cb::MAP_CHUNK => {
                let cx = read_i32(&mut s)?;
                let cz = read_i32(&mut s)?;
                ServerEvent::RawChunk { cx, cz, data: s.to_vec(), num_sections: self.num_sections }
            }
            play_cb::UNLOAD_CHUNK => {
                let cz = read_i32(&mut s)?; // Z comes before X on the wire
                let cx = read_i32(&mut s)?;
                ServerEvent::UnloadChunk { cx, cz }
            }
            play_cb::BLOCK_CHANGE => {
                let (x, y, z) = decode_position(read_i64(&mut s)?);
                let state_id = read_varint(&mut s)? as u32;
                ServerEvent::BlockChange { x, y, z, solid: blocks::is_solid(state_id) }
            }
            play_cb::MULTI_BLOCK_CHANGE => {
                let coords = read_i64(&mut s)?;
                let sec_x = (coords >> 42) as i32;
                let sec_z = ((coords << 22) >> 42) as i32;
                let sec_y = ((coords << 44) >> 44) as i32;
                let count = usize::try_from(read_varint(&mut s)?)?;
                let mut changes = Vec::with_capacity(count);
                for _ in 0..count {
                    let rec = read_varlong(&mut s)? as u64;
                    let lx = ((rec >> 8) & 0xF) as i32;
                    let lz = ((rec >> 4) & 0xF) as i32;
                    let ly = (rec & 0xF) as i32;
                    let state_id = (rec >> 12) as u32;
                    changes.push((sec_x * 16 + lx, sec_y * 16 + ly, sec_z * 16 + lz, blocks::is_solid(state_id)));
                }
                ServerEvent::MultiBlockChange { changes }
            }
            _ => ServerEvent::Ignored,
        };

        Ok(ev)
    }
}

impl Writer1_21_4 {
    pub async fn send_keep_alive(&mut self, id: i64) -> Result<()> {
        write_packet(&mut self.stream, play_sb::KEEP_ALIVE, &id.to_be_bytes(), self.compression).await
    }

    pub async fn send_pong(&mut self, id: i32) -> Result<()> {
        write_packet(&mut self.stream, play_sb::PONG, &id.to_be_bytes(), self.compression).await
    }

    pub async fn send_teleport_confirm(&mut self, teleport_id: i32) -> Result<()> {
        let mut buf = Vec::new();
        write_varint(teleport_id, &mut buf);
        write_packet(&mut self.stream, play_sb::TELEPORT_CONFIRM, &buf, self.compression).await
    }

    pub async fn send_chunk_batch_received(&mut self, chunks_per_tick: f32) -> Result<()> {
        write_packet(&mut self.stream, play_sb::CHUNK_BATCH_RECEIVED, &chunks_per_tick.to_be_bytes(), self.compression).await
    }

    pub async fn send_player_loaded(&mut self) -> Result<()> {
        write_packet(&mut self.stream, play_sb::PLAYER_LOADED, &[], self.compression).await
    }

    pub async fn send_position(&mut self, x: f64, y: f64, z: f64, on_ground: bool) -> Result<()> {
        let mut buf = Vec::with_capacity(25);
        buf.extend_from_slice(&x.to_be_bytes());
        buf.extend_from_slice(&y.to_be_bytes());
        buf.extend_from_slice(&z.to_be_bytes());
        buf.push(u8::from(on_ground));
        write_packet(&mut self.stream, play_sb::POSITION, &buf, self.compression).await
    }

    pub async fn send_position_look(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32, on_ground: bool) -> Result<()> {
        let mut buf = Vec::with_capacity(33);
        buf.extend_from_slice(&x.to_be_bytes());
        buf.extend_from_slice(&y.to_be_bytes());
        buf.extend_from_slice(&z.to_be_bytes());
        buf.extend_from_slice(&yaw.to_be_bytes());
        buf.extend_from_slice(&pitch.to_be_bytes());
        buf.push(u8::from(on_ground));
        write_packet(&mut self.stream, play_sb::POSITION_LOOK, &buf, self.compression).await
    }

    pub async fn send_look(&mut self, yaw: f32, pitch: f32, on_ground: bool) -> Result<()> {
        let mut buf = Vec::with_capacity(9);
        buf.extend_from_slice(&yaw.to_be_bytes());
        buf.extend_from_slice(&pitch.to_be_bytes());
        buf.push(u8::from(on_ground));
        write_packet(&mut self.stream, play_sb::LOOK, &buf, self.compression).await
    }

    pub async fn send_flying(&mut self, on_ground: bool) -> Result<()> {
        write_packet(&mut self.stream, play_sb::FLYING, &[u8::from(on_ground)], self.compression).await
    }

    pub async fn send_respawn(&mut self) -> Result<()> {
        let mut buf = Vec::new();
        write_varint(0, &mut buf);
        write_packet(&mut self.stream, play_sb::CLIENT_COMMAND, &buf, self.compression).await
    }

    pub async fn send_chat(&mut self, msg: &str) -> Result<()> {
        if let Some(cmd) = msg.strip_prefix('/') {
            let mut buf = Vec::new();
            write_string(cmd, &mut buf);
            write_packet(&mut self.stream, play_sb::CHAT_COMMAND, &buf, self.compression).await
        } else {
            let trimmed: String = msg.chars().take(256).collect();
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64;
            let mut buf = Vec::with_capacity(trimmed.len() + 28);
            write_string(&trimmed, &mut buf);
            buf.extend_from_slice(&ts.to_be_bytes());
            buf.extend_from_slice(&0i64.to_be_bytes());
            buf.push(0);
            write_varint(0, &mut buf);
            buf.extend_from_slice(&[0u8; 3]);
            write_packet(&mut self.stream, play_sb::CHAT_MESSAGE, &buf, self.compression).await
        }
    }

    // vanilla 1.21.4 requires tick_end after movement packets each tick
    pub async fn send_tick_end(&mut self) -> Result<()> {
        write_packet(&mut self.stream, play_sb::TICK_END, &[], self.compression).await
    }
}
