use std::io::{Read, Write};
use anyhow::{bail, Result};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub fn write_varint(val: i32, out: &mut Vec<u8>) {
    let mut v = val as u32;
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

pub fn read_varint(buf: &mut &[u8]) -> Result<i32> {
    let mut result: u32 = 0;
    for shift in (0..35).step_by(7) {
        if buf.is_empty() {
            bail!("unexpected EOF reading VarInt");
        }
        let b = buf[0];
        *buf = &buf[1..];
        result |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok(result as i32);
        }
    }
    bail!("VarInt too long")
}

pub async fn read_varint_async<R: AsyncRead + Unpin>(reader: &mut R) -> Result<i32> {
    let mut result: u32 = 0;
    for shift in (0..35).step_by(7) {
        let b = reader.read_u8().await?;
        result |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok(result as i32);
        }
    }
    bail!("VarInt too long")
}

pub fn write_string(s: &str, out: &mut Vec<u8>) {
    let bytes = s.as_bytes();
    write_varint(bytes.len() as i32, out);
    out.extend_from_slice(bytes);
}

pub fn read_string(buf: &mut &[u8]) -> Result<String> {
    let len = usize::try_from(read_varint(buf)?)?;
    if buf.len() < len {
        bail!("unexpected EOF reading String");
    }
    let s = std::str::from_utf8(&buf[..len])?.to_string();
    *buf = &buf[len..];
    Ok(s)
}

pub fn decode_position(v: i64) -> (i32, i32, i32) {
    let x = (v >> 38) as i32;
    let z = ((v << 26) >> 38) as i32;
    let y = ((v << 52) >> 52) as i32;
    (x, y, z)
}

#[allow(dead_code)]
pub fn encode_position(x: i32, y: i32, z: i32) -> i64 {
    (((x as i64) & 0x3FFFFFF) << 38) | (((z as i64) & 0x3FFFFFF) << 12) | ((y as i64) & 0xFFF)
}

pub async fn read_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
    compression_threshold: Option<i32>,
) -> Result<(i32, Vec<u8>)> {
    let packet_len = read_varint_async(reader).await?;
    if packet_len <= 0 || packet_len > (1 << 21) {
        bail!("invalid packet length: {packet_len}");
    }

    let mut raw = vec![0u8; packet_len as usize];
    reader.read_exact(&mut raw).await?;

    let decompressed = match compression_threshold {
        Some(t) if t >= 0 => {
            let mut slice = raw.as_slice();
            let data_len = read_varint(&mut slice)?;
            if data_len < 0 {
                bail!("negative uncompressed length: {data_len}");
            }
            if data_len == 0 {
                slice.to_vec()
            } else {
                let mut decoder = ZlibDecoder::new(slice);
                let mut out = Vec::with_capacity(data_len as usize);
                decoder.read_to_end(&mut out)?;
                out
            }
        }
        _ => raw,
    };

    let mut slice = decompressed.as_slice();
    let packet_id = read_varint(&mut slice)?;
    Ok((packet_id, slice.to_vec()))
}

pub async fn write_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    packet_id: i32,
    payload: &[u8],
    compression_threshold: Option<i32>,
) -> Result<()> {
    let mut inner = Vec::with_capacity(5 + payload.len());
    write_varint(packet_id, &mut inner);
    inner.extend_from_slice(payload);

    let frame_body = match compression_threshold {
        Some(t) if t >= 0 => {
            let mut out = Vec::new();
            if inner.len() >= t as usize {
                write_varint(inner.len() as i32, &mut out);
                let mut encoder = ZlibEncoder::new(out, Compression::default());
                encoder.write_all(&inner)?;
                encoder.finish()?
            } else {
                write_varint(0, &mut out);
                out.extend_from_slice(&inner);
                out
            }
        }
        _ => inner,
    };

    let mut final_buf = Vec::with_capacity(5 + frame_body.len());
    write_varint(frame_body.len() as i32, &mut final_buf);
    final_buf.extend_from_slice(&frame_body);

    writer.write_all(&final_buf).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip() {
        for val in [0, 1, 127, 128, 769, -1, i32::MAX, i32::MIN] {
            let mut buf = Vec::new();
            write_varint(val, &mut buf);
            let mut slice = buf.as_slice();
            assert_eq!(read_varint(&mut slice).unwrap(), val);
            assert!(slice.is_empty());
        }
    }

    #[test]
    fn position_roundtrip() {
        assert_eq!(decode_position(encode_position(-123, 64, 456)), (-123, 64, 456));
    }
}
