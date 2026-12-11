pub mod codec;
pub mod v1_21_4;

use anyhow::{bail, Result};

pub type RawSection = Option<Box<[u64; 64]>>;

pub enum ServerEvent {
    Login {
        dimension_min_y: i32,
        dimension_height: i32,
    },
    Respawn {
        dimension_min_y: i32,
        dimension_height: i32,
    },
    Position {
        teleport_id: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: i32,
    },
    RawChunk {
        cx: i32,
        cz: i32,
        data: Vec<u8>,
        num_sections: usize,
    },
    UnloadChunk {
        cx: i32,
        cz: i32,
    },
    BlockChange {
        x: i32,
        y: i32,
        z: i32,
        solid: bool,
    },
    MultiBlockChange {
        changes: Vec<(i32, i32, i32, bool)>,
    },
    ChunkBatchFinished,
    KeepAlive(i64),
    Ping(i32),
    Health(f32),
    Chat {
        sender: Option<String>,
        text: String,
    },
    StartConfiguration,
    Disconnect(String),
    Ignored,
}

pub fn read_bytes<'a>(buf: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    if buf.len() < len {
        bail!("unexpected EOF: need {len} bytes, got {}", buf.len());
    }
    let (head, tail) = buf.split_at(len);
    *buf = tail;
    Ok(head)
}

pub fn read_u8(buf: &mut &[u8]) -> Result<u8> {
    Ok(read_bytes(buf, 1)?[0])
}

pub fn read_u16(buf: &mut &[u8]) -> Result<u16> {
    Ok(u16::from_be_bytes(read_bytes(buf, 2)?.try_into()?))
}

pub fn read_bool(buf: &mut &[u8]) -> Result<bool> {
    Ok(read_u8(buf)? != 0)
}

pub fn read_i16(buf: &mut &[u8]) -> Result<i16> {
    Ok(i16::from_be_bytes(read_bytes(buf, 2)?.try_into()?))
}

pub fn read_i32(buf: &mut &[u8]) -> Result<i32> {
    Ok(i32::from_be_bytes(read_bytes(buf, 4)?.try_into()?))
}

pub fn read_i64(buf: &mut &[u8]) -> Result<i64> {
    Ok(i64::from_be_bytes(read_bytes(buf, 8)?.try_into()?))
}

pub fn read_f32(buf: &mut &[u8]) -> Result<f32> {
    Ok(f32::from_be_bytes(read_bytes(buf, 4)?.try_into()?))
}

pub fn read_f64(buf: &mut &[u8]) -> Result<f64> {
    Ok(f64::from_be_bytes(read_bytes(buf, 8)?.try_into()?))
}

pub fn read_varlong(buf: &mut &[u8]) -> Result<i64> {
    let mut result: u64 = 0;
    for shift in (0..70).step_by(7) {
        let b = read_u8(buf)?;
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(result as i64);
        }
    }
    bail!("VarLong too long")
}
