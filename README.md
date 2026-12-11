# dream-bots

Modular headless Minecraft Java Edition client and bot library written in Rust.
Currently targets **1.21.4 (protocol 769)** on offline-mode servers.

## Workspace layout

| Crate | Purpose |
|---|---|
| `dream-gravity` | Block bitset world storage, AABB collisions, gravity, walking, and `look_at` math (`std` only) |
| `dream-protocols` | Packet framing, `VarInt`/NBT codecs, `1.21.4` packets, chunk parser, and compile-time `blocks.json` collision bitset |
| `dream-player` | Async bot driver (`Bot`, `BotHandle`, `BotEvent`), shared refcounted `World`, chat, respawn, and movement |
| `dream-bots` | Interactive CLI runner for spawning and controlling a swarm from stdin |

## Requirements

- Rust toolchain (edition 2024)
- `crates/dream-protocols/data/1.21.4/blocks.json` (from `PrismarineJS/minecraft-data`)

## Quickstart

Run unit tests across the workspace:

```bash
cargo test --workspace
```

Run a single bot example:

```bash
cargo run -p dream-player --example basic -- 127.0.0.1:25565 DreamBot_0
```

Run the swarm CLI (`<addr> [count] [join_delay_ms]`):

```bash
cargo run -p dream-bots -- 127.0.0.1:25565 5 4200
```

> Note: Paper/Spigot defaults to `connection-throttle: 4000`, so the default join delay is `4200` ms. If your server has throttling disabled, pass `0` or `100` as the third argument.

## Interactive CLI commands

| Command | Action |
|---|---|
| `<text>` | Send chat message from all connected bots |
| `/<command>` | Execute server command from all bots |
| `@<id> <text>` | Send message or command from a specific bot |
| `!pos` | Print local position, yaw, HP, and ground state |
| `!jump` | Make all bots jump |
| `!goto <x> <z>` | Walk straight toward `(x, z)` with 1-block auto-jump |
| `!look <yaw> <pitch>` | Set head rotation |
| `!stop` | Stop current movement / `goto` |

## Library usage (`dream-player`)

```rust
use dream_player::{Bot, BotEvent};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut bot = Bot::connect("127.0.0.1:25565", "DreamBot_0").await?;

    while let Some(ev) = bot.next_event().await {
        match ev {
            BotEvent::Spawned { x, y, z } => {
                println!("spawned at {x:.1}, {y:.1}, {z:.1}");
                bot.chat("hello");
            }
            BotEvent::Chat { text, .. } if text == "!jump" => {
                bot.jump();
            }
            BotEvent::Died => bot.respawn(),
            BotEvent::Disconnected(reason) => {
                println!("disconnected: {reason}");
                break;
            }
            _ => {}
        }
    }

    Ok(())
}
```

## Notes & limitations

- Offline-mode authentication only (`online-mode=false`).
- `goto` uses direct steering + 1-block auto-jump (no A* pathfinding around walls yet).
- Multiple bots sharing `dream_player::shared_world()` keep a single refcounted copy of loaded chunks in memory.

## Disclaimer & credits

- Intended for educational purposes and testing your own servers.
- I am not responsible for others
- Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
- Block state collision data (`blocks.json`) is sourced from `PrismarineJS/minecraft-data` (MIT).
