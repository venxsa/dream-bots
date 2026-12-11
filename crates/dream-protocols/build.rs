use std::{env, fs, path::Path};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlockDef {
    min_state_id: u32,
    max_state_id: u32,
    bounding_box: String,
}

fn main() {
    println!("cargo:rerun-if-changed=data/1.21.4/blocks.json");

    let raw = fs::read_to_string("data/1.21.4/blocks.json")
        .expect("missing data/1.21.4/blocks.json");
    let blocks: Vec<BlockDef> = serde_json::from_str(&raw)
        .expect("invalid blocks.json");

    let max_id = blocks.iter().map(|b| b.max_state_id).max().unwrap_or(0) as usize;
    let mut words = vec![0u64; (max_id / 64) + 1];

    for b in blocks {
        if b.bounding_box == "block" {
            for id in b.min_state_id..=b.max_state_id {
                let idx = id as usize;
                words[idx >> 6] |= 1u64 << (idx & 63);
            }
        }
    }

    let out_dir = env::var("OUT_DIR").unwrap();
    let dest = Path::new(&out_dir).join("blocks_1_21_4.rs");

    let mut code = String::from("pub static SOLID_BITSET: &[u64] = &[\n");
    for chunk in words.chunks(8) {
        code.push_str("    ");
        for w in chunk {
            code.push_str(&format!("0x{w:016x},"));
        }
        code.push('\n');
    }
    code.push_str("];\n");

    fs::write(dest, code).unwrap();
}
