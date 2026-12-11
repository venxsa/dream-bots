use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use dream_player::{shared_world, Bot, BotConfig, BotEvent, BotHandle};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let addr = args.get(1).cloned().unwrap_or_else(|| "127.0.0.1:25565".into());
    let count: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let delay_ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4200);

    println!("dream-bots: connecting {count} bot(s) to {addr} (delay {delay_ms}ms)");
    println!("commands: <msg> | /cmd | @<id> <msg> | !pos | !jump | !goto <x> <z> | !look <yaw> <pitch> | !stop");

    let world = shared_world();
    let bots: Arc<Mutex<Vec<(usize, String, BotHandle)>>> = Arc::new(Mutex::new(Vec::new()));

    let bots_stdin = bots.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let list = bots_stdin.lock().unwrap();
            if line == "!pos" {
                for (_, nick, h) in list.iter() {
                    let s = h.state();
                    println!("[{nick}] {:.1}, {:.1}, {:.1} | yaw={:.0} hp={:.0} ground={}", s.x, s.y, s.z, s.yaw, s.hp, s.on_ground);
                }
            } else if line == "!jump" {
                for (_, _, h) in list.iter() {
                    h.jump();
                }
            } else if line == "!stop" {
                for (_, _, h) in list.iter() {
                    h.stop();
                }
            } else if let Some(args) = line.strip_prefix("!goto ") {
                let mut p = args.split_whitespace();
                if let (Some(Ok(x)), Some(Ok(z))) = (p.next().map(str::parse), p.next().map(str::parse)) {
                    for (_, _, h) in list.iter() {
                        h.goto(x, z);
                    }
                }
            } else if let Some(args) = line.strip_prefix("!look ") {
                let mut p = args.split_whitespace();
                if let (Some(Ok(yaw)), Some(Ok(pitch))) = (p.next().map(str::parse), p.next().map(str::parse)) {
                    for (_, _, h) in list.iter() {
                        h.look(yaw, pitch);
                    }
                }
            } else if let Some(rest) = line.strip_prefix('@') {
                if let Some((target, msg)) = rest.split_once(' ') {
                    if let Ok(target_id) = target.parse::<usize>() {
                        for (id, _, h) in list.iter() {
                            if *id == target_id {
                                h.chat(msg);
                            }
                        }
                    }
                }
            } else {
                for (_, _, h) in list.iter() {
                    h.chat(line);
                }
            }
        }
    });

    let mut tasks = Vec::with_capacity(count);
    for i in 0..count {
        let nick = format!("DreamBot_{i}");
        let cfg = BotConfig::new(addr.clone(), nick.clone()).with_world(world.clone());
        let bots_ref = bots.clone();

        tasks.push(tokio::spawn(async move {
            let mut bot = match Bot::connect_with(cfg).await {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("[{nick}] error: {e}");
                    return;
                }
            };
            bots_ref.lock().unwrap().push((i, nick.clone(), bot.handle()));

            while let Some(ev) = bot.next_event().await {
                match ev {
                    BotEvent::Spawned { x, y, z } => {
                        println!("[{nick}] joined ({x:.1}, {y:.1}, {z:.1})");
                    }
                    BotEvent::Arrived { x, z } => {
                        println!("[{nick}] arrived ({x:.1}, {z:.1})");
                    }
                    BotEvent::Chat { sender, text } if i == 0 => match sender {
                        Some(s) => println!("[chat] <{s}> {text}"),
                        None => println!("[server] {text}"),
                    },
                    BotEvent::Died => {
                        println!("[{nick}] died, respawning");
                        bot.respawn();
                    }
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
