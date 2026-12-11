use std::time::Duration;
use dream_player::{shared_world, Bot, BotConfig, BotEvent};

#[tokio::main]
async fn main() {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:25565".into());
    let count: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(3);
    let delay_ms: u64 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(4200);

    let world = shared_world();
    let mut tasks = Vec::with_capacity(count);

    for i in 0..count {
        let nick = format!("DreamBot_{i}");
        let cfg = BotConfig::new(addr.clone(), nick.clone()).with_world(world.clone());

        tasks.push(tokio::spawn(async move {
            let mut bot = match Bot::connect_with(cfg).await {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("[{nick}] connect failed: {e}");
                    return;
                }
            };

            while let Some(ev) = bot.next_event().await {
                match ev {
                    BotEvent::Spawned { x, y, z } => {
                        println!("[{nick}] spawned ({x:.1}, {y:.1}, {z:.1})");
                    }
                    BotEvent::Chat { sender, text } if i == 0 => match sender {
                        Some(s) => println!("[chat] <{s}> {text}"),
                        None => println!("[server] {text}"),
                    },
                    BotEvent::Died => bot.respawn(),
                    BotEvent::Disconnected(reason) => {
                        println!("[{nick}] disconnected: {reason}");
                        break;
                    }
                    _ => {}
                }
            }
        }));

        if i + 1 < count && delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }

    for t in tasks {
        let _ = t.await;
    }
}
