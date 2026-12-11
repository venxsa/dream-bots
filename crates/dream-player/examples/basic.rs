use dream_player::{Bot, BotEvent};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:25565".into());
    let nick = std::env::args().nth(2).unwrap_or_else(|| "DreamBot_0".into());

    let mut bot = Bot::connect(addr, &nick).await?;

    while let Some(ev) = bot.next_event().await {
        match ev {
            BotEvent::Spawned { x, y, z } => {
                println!("[{nick}] spawned at {x:.1}, {y:.1}, {z:.1}");
            }
            BotEvent::Arrived { x, z } => {
                println!("[{nick}] arrived at {x:.1}, {z:.1}");
            }
            BotEvent::Chat { sender, text } => {
                match &sender {
                    Some(name) => println!("<{name}> {text}"),
                    None => println!("[server] {text}"),
                }
                if sender.as_deref() != Some(&nick) {
                    if text == "!ping" {
                        bot.chat("pong");
                    } else if text == "!jump" {
                        bot.jump();
                    } else if text == "!stop" {
                        bot.stop();
                    } else if let Some(coords) = text.strip_prefix("!goto ") {
                        let mut parts = coords.split_whitespace();
                        if let (Some(Ok(x)), Some(Ok(z))) = (
                            parts.next().map(str::parse::<f64>),
                            parts.next().map(str::parse::<f64>),
                        ) {
                            bot.goto(x, z);
                        }
                    }
                }
            }
            BotEvent::Died => {
                println!("[{nick}] died, respawning");
                bot.respawn();
            }
            BotEvent::Disconnected(reason) => {
                println!("[{nick}] disconnected: {reason}");
                break;
            }
            BotEvent::Health(_) => {}
        }
    }

    Ok(())
}
