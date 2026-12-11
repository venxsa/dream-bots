use anyhow::{bail, Result};
use crate::{
    codec::read_varint,
    read_bytes, read_i16, read_i32, read_i64, read_u16, read_u8, RawSection,
};
use crate::v1_21_4::blocks;

pub fn skip_nbt(buf: &mut &[u8]) -> Result<()> {
    let tag_type = read_u8(buf)?;
    if tag_type != 0 {
        skip_nbt_payload(tag_type, buf)?;
    }
    Ok(())
}

pub fn nbt_to_plain_text(buf: &mut &[u8]) -> Result<String> {
    let tag_type = read_u8(buf)?;
    if tag_type == 0 {
        return Ok(String::new());
    }
    let mut out = String::new();
    extract_nbt_text(tag_type, buf, &mut out)?;
    Ok(out)
}

fn format_translate(key: &str, with: &[String]) -> String {
    match key {
        "multiplayer.player.joined" if !with.is_empty() => format!("{} joined", with[0]),
        "multiplayer.player.left" if !with.is_empty() => format!("{} left", with[0]),
        "chat.type.text" if with.len() >= 2 => format!("<{}> {}", with[0], with[1..].join(" ")),
        "chat.type.announcement" if with.len() >= 2 => {
            format!("[{}] {}", with[0], with[1..].join(" "))
        }
        "command.unknown.command" => "unknown command: ".into(),
        "command.context.here" => " <--[here]".into(),
        _ if !with.is_empty() => format!("{key}: {}", with.join(", ")),
        _ => key.to_string(),
    }
}

fn extract_nbt_text(tag_type: u8, buf: &mut &[u8], out: &mut String) -> Result<()> {
    match tag_type {
        8 => {
            let len = read_u16(buf)? as usize;
            out.push_str(&String::from_utf8_lossy(read_bytes(buf, len)?));
        }
        9 => {
            let elem_type = read_u8(buf)?;
            let count = usize::try_from(read_i32(buf)?)?;
            for _ in 0..count {
                extract_nbt_text(elem_type, buf, out)?;
            }
        }
        10 => {
            let mut text = String::new();
            let mut translate: Option<String> = None;
            let mut extra = String::new();
            let mut with = Vec::new();

            loop {
                let child = read_u8(buf)?;
                if child == 0 {
                    break;
                }
                let name_len = read_u16(buf)? as usize;
                let name = String::from_utf8_lossy(read_bytes(buf, name_len)?).into_owned();

                match (name.as_str(), child) {
                    ("text", 8) => extract_nbt_text(8, buf, &mut text)?,
                    ("translate", 8) => {
                        let mut k = String::new();
                        extract_nbt_text(8, buf, &mut k)?;
                        translate = Some(k);
                    }
                    ("extra", 9) => extract_nbt_text(9, buf, &mut extra)?,
                    ("with", 9) => {
                        let elem = read_u8(buf)?;
                        let count = usize::try_from(read_i32(buf)?)?;
                        for _ in 0..count {
                            let mut part = String::new();
                            extract_nbt_text(elem, buf, &mut part)?;
                            if !part.is_empty() {
                                with.push(part);
                            }
                        }
                    }
                    _ => skip_nbt_payload(child, buf)?,
                }
            }

            if !text.is_empty() {
                out.push_str(&text);
            } else if let Some(key) = translate {
                out.push_str(&format_translate(&key, &with));
            }
            out.push_str(&extra);
        }
        other => skip_nbt_payload(other, buf)?,
    }
    Ok(())
}

fn skip_nbt_payload(tag_type: u8, buf: &mut &[u8]) -> Result<()> {
    match tag_type {
        0 => {}
        1 => { read_bytes(buf, 1)?; }
        2 => { read_bytes(buf, 2)?; }
        3 | 5 => { read_bytes(buf, 4)?; }
        4 | 6 => { read_bytes(buf, 8)?; }
        7 => {
            let len = usize::try_from(read_i32(buf)?)?;
            read_bytes(buf, len)?;
        }
        8 => {
            let len = read_u16(buf)? as usize;
            read_bytes(buf, len)?;
        }
        9 => {
            let elem = read_u8(buf)?;
            let count = usize::try_from(read_i32(buf)?)?;
            for _ in 0..count {
                skip_nbt_payload(elem, buf)?;
            }
        }
        10 => loop {
            let child = read_u8(buf)?;
            if child == 0 {
                break;
            }
            let len = read_u16(buf)? as usize;
            read_bytes(buf, len)?;
            skip_nbt_payload(child, buf)?;
        },
        11 => {
            let count = usize::try_from(read_i32(buf)?)?;
            read_bytes(buf, count * 4)?;
        }
        12 => {
            let count = usize::try_from(read_i32(buf)?)?;
            read_bytes(buf, count * 8)?;
        }
        other => bail!("unknown NBT tag: {other}"),
    }
    Ok(())
}

pub fn parse_dimension_nbt(buf: &mut &[u8]) -> Result<(i32, i32)> {
    let tag_type = read_u8(buf)?;
    if tag_type != 10 {
        if tag_type != 0 {
            skip_nbt_payload(tag_type, buf)?;
        }
        return Ok((-64, 384));
    }

    let mut min_y = None;
    let mut height = None;

    loop {
        let child = read_u8(buf)?;
        if child == 0 {
            break;
        }
        let len = read_u16(buf)? as usize;
        let name = std::str::from_utf8(read_bytes(buf, len)?)?;
        if child == 3 && name == "min_y" {
            min_y = Some(read_i32(buf)?);
        } else if child == 3 && name == "height" {
            height = Some(read_i32(buf)?);
        } else {
            skip_nbt_payload(child, buf)?;
        }
    }

    Ok((min_y.unwrap_or(-64), height.unwrap_or(384)))
}

fn read_block_section(buf: &mut &[u8]) -> Result<RawSection> {
    let _block_count = read_i16(buf)?;
    let bpe = read_u8(buf)?;

    if bpe == 0 {
        let val = read_varint(buf)? as u32;
        let arr_len = usize::try_from(read_varint(buf)?)?;
        read_bytes(buf, arr_len * 8)?;
        return Ok(if blocks::is_solid(val) {
            Some(Box::new([u64::MAX; 64]))
        } else {
            None
        });
    }

    let (eff_bpe, palette) = if bpe <= 8 {
        let pal_len = usize::try_from(read_varint(buf)?)?;
        let mut pal = Vec::with_capacity(pal_len);
        for _ in 0..pal_len {
            pal.push(read_varint(buf)? as u32);
        }
        (bpe.max(4) as usize, Some(pal))
    } else {
        (bpe as usize, None)
    };

    let arr_len = usize::try_from(read_varint(buf)?)?;
    let mut longs = Vec::with_capacity(arr_len);
    for _ in 0..arr_len {
        longs.push(read_i64(buf)? as u64);
    }

    let per_long = 64 / eff_bpe;
    let mask = (1u64 << eff_bpe) - 1;
    let mut bits = [0u64; 64];
    let mut any = false;

    for i in 0..4096 {
        let idx = i / per_long;
        let shift = (i % per_long) * eff_bpe;
        let raw = longs.get(idx).map(|w| ((w >> shift) & mask) as usize).unwrap_or(0);
        let state_id = match &palette {
            Some(pal) => pal.get(raw).copied().unwrap_or(0),
            None => raw as u32,
        };
        if blocks::is_solid(state_id) {
            bits[i >> 6] |= 1u64 << (i & 63);
            any = true;
        }
    }

    Ok(if any { Some(Box::new(bits)) } else { None })
}

fn skip_biome_container(buf: &mut &[u8]) -> Result<()> {
    let bpe = read_u8(buf)?;
    if bpe == 0 {
        let _ = read_varint(buf)?;
    } else if bpe <= 3 {
        let len = usize::try_from(read_varint(buf)?)?;
        for _ in 0..len {
            let _ = read_varint(buf)?;
        }
    }
    let arr_len = usize::try_from(read_varint(buf)?)?;
    read_bytes(buf, arr_len * 8)?;
    Ok(())
}

pub fn parse_map_chunk_body(buf: &mut &[u8], num_sections: usize) -> Result<Vec<RawSection>> {
    skip_nbt(buf)?;
    let data_len = usize::try_from(read_varint(buf)?)?;
    let mut data = read_bytes(buf, data_len)?;

    let mut sections = Vec::with_capacity(num_sections);
    for _ in 0..num_sections {
        sections.push(read_block_section(&mut data)?);
        skip_biome_container(&mut data)?;
    }
    Ok(sections)
}
