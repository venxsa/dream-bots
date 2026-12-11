use std::{
    collections::HashSet,
    sync::{Arc, RwLock},
    time::Duration,
};
use anyhow::Result;
use dream_gravity::{Chunk, MoveInput, PhysicsState, World};
use dream_protocols::{
    v1_21_4::{self, chunk, Reader1_21_4, Writer1_21_4},
    ServerEvent,
};
use tokio::{
    sync::mpsc,
    time::{self, MissedTickBehavior},
};

pub type SharedWorld = Arc<RwLock<World>>;

pub fn shared_world() -> SharedWorld {
    Arc::new(RwLock::new(World::default()))
}

#[derive(Clone)]
pub struct BotConfig {
    pub addr: String,
    pub username: String,
    pub world: SharedWorld,
}

impl BotConfig {
    pub fn new(addr: impl Into<String>, username: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            username: username.into(),
            world: shared_world(),
        }
    }

    pub fn with_world(mut self, world: SharedWorld) -> Self {
        self.world = world;
        self
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BotSnapshot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub hp: f32,
    pub on_ground: bool,
    pub ready: bool,
}

#[derive(Debug, Clone)]
pub enum BotEvent {
    Spawned { x: f64, y: f64, z: f64 },
    Arrived { x: f64, z: f64 },
    Chat { sender: Option<String>, text: String },
    Health(f32),
    Died,
    Disconnected(String),
}

enum BotCommand {
    Chat(String),
    Jump,
    Look { yaw: f32, pitch: f32 },
    LookAt { x: f64, y: f64, z: f64 },
    SetMove(MoveInput),
    Goto { x: f64, z: f64 },
    Stop,
    Respawn,
    Disconnect,
}

#[derive(Clone)]
pub struct BotHandle {
    cmd_tx: mpsc::UnboundedSender<BotCommand>,
    state: Arc<RwLock<BotSnapshot>>,
}

impl BotHandle {
    pub fn chat(&self, msg: impl Into<String>) {
        let _ = self.cmd_tx.send(BotCommand::Chat(msg.into()));
    }

    pub fn jump(&self) {
        let _ = self.cmd_tx.send(BotCommand::Jump);
    }

    pub fn look(&self, yaw: f32, pitch: f32) {
        let _ = self.cmd_tx.send(BotCommand::Look { yaw, pitch });
    }

    pub fn look_at(&self, x: f64, y: f64, z: f64) {
        let _ = self.cmd_tx.send(BotCommand::LookAt { x, y, z });
    }

    pub fn set_move(&self, forward: f32, strafe: f32) {
        let _ = self.cmd_tx.send(BotCommand::SetMove(MoveInput { forward, strafe }));
    }

    pub fn goto(&self, x: f64, z: f64) {
        let _ = self.cmd_tx.send(BotCommand::Goto { x, z });
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(BotCommand::Stop);
    }

    pub fn respawn(&self) {
        let _ = self.cmd_tx.send(BotCommand::Respawn);
    }

    pub fn disconnect(&self) {
        let _ = self.cmd_tx.send(BotCommand::Disconnect);
    }

    pub fn state(&self) -> BotSnapshot {
        *self.state.read().unwrap()
    }
}

pub struct Bot {
    handle: BotHandle,
    ev_rx: mpsc::Receiver<BotEvent>,
}

impl Bot {
    pub async fn connect(addr: impl Into<String>, username: impl Into<String>) -> Result<Self> {
        Self::connect_with(BotConfig::new(addr, username)).await
    }

    pub async fn connect_with(cfg: BotConfig) -> Result<Self> {
        let (reader, writer) = v1_21_4::connect(&cfg.addr, &cfg.username).await?;
        let (ev_tx, ev_rx) = mpsc::channel(128);
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let state = Arc::new(RwLock::new(BotSnapshot {
            hp: 20.0,
            ..Default::default()
        }));

        let handle = BotHandle {
            cmd_tx,
            state: state.clone(),
        };

        tokio::spawn(drive(reader, writer, cfg.world, state, ev_tx, cmd_rx));
        Ok(Self { handle, ev_rx })
    }

    pub async fn next_event(&mut self) -> Option<BotEvent> {
        self.ev_rx.recv().await
    }

    pub fn handle(&self) -> BotHandle {
        self.handle.clone()
    }

    pub fn chat(&self, msg: impl Into<String>) { self.handle.chat(msg); }
    pub fn jump(&self) { self.handle.jump(); }
    pub fn look(&self, yaw: f32, pitch: f32) { self.handle.look(yaw, pitch); }
    pub fn look_at(&self, x: f64, y: f64, z: f64) { self.handle.look_at(x, y, z); }
    pub fn set_move(&self, forward: f32, strafe: f32) { self.handle.set_move(forward, strafe); }
    pub fn goto(&self, x: f64, z: f64) { self.handle.goto(x, z); }
    pub fn stop(&self) { self.handle.stop(); }
    pub fn respawn(&self) { self.handle.respawn(); }
    pub fn disconnect(&self) { self.handle.disconnect(); }
    pub fn state(&self) -> BotSnapshot { self.handle.state() }
}

struct ChunkGuard {
    world: SharedWorld,
    loaded: HashSet<(i32, i32)>,
}

impl ChunkGuard {
    fn release_all(&mut self) {
        if self.loaded.is_empty() {
            return;
        }
        let mut w = self.world.write().unwrap();
        for (cx, cz) in self.loaded.drain() {
            w.release_chunk(cx, cz);
        }
    }
}

impl Drop for ChunkGuard {
    fn drop(&mut self) {
        self.release_all();
    }
}

async fn drive(
    reader: Reader1_21_4,
    mut writer: Writer1_21_4,
    world: SharedWorld,
    state: Arc<RwLock<BotSnapshot>>,
    ev_tx: mpsc::Sender<BotEvent>,
    mut cmd_rx: mpsc::UnboundedReceiver<BotCommand>,
) {
    let mut chunks = ChunkGuard {
        world: world.clone(),
        loaded: HashSet::new(),
    };
    let mut phys = PhysicsState::default();
    let mut input = MoveInput::default();
    let mut goto_target: Option<(f64, f64)> = None;
    let mut hp = 20.0f32;
    let mut has_pos = false;
    let mut ready = false;
    let mut sent_loaded = false;
    let mut ticks_since_pos: u8 = 0;

    let mut tick_interval = time::interval(Duration::from_millis(50));
    tick_interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut read_fut = Box::pin(reader.into_next_event());

    let sync_state = |phys: &PhysicsState, hp: f32, ready: bool| {
        let mut s = state.write().unwrap();
        s.x = phys.x;
        s.y = phys.y;
        s.z = phys.z;
        s.yaw = phys.yaw;
        s.pitch = phys.pitch;
        s.hp = hp;
        s.on_ground = phys.on_ground;
        s.ready = ready;
    };

    loop {
        tokio::select! {
            res = &mut read_fut => {
                let (ev, mut r) = match res {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = ev_tx.try_send(BotEvent::Disconnected(e.to_string()));
                        break;
                    }
                };

                match ev {
                    ServerEvent::Login { dimension_min_y, dimension_height } => {
                        world.write().unwrap().ensure_dimensions(dimension_min_y, dimension_height);
                    }
                    ServerEvent::Respawn { dimension_min_y, dimension_height } => {
                        world.write().unwrap().ensure_dimensions(dimension_min_y, dimension_height);
                        chunks.release_all();
                        goto_target = None;
                        input = MoveInput::default();
                        has_pos = false;
                        ready = false;
                        sync_state(&phys, hp, ready);
                    }
                    ServerEvent::Position { teleport_id, x, y, z, yaw, pitch, flags } => {
                        phys.x = if flags & 0x01 != 0 { phys.x + x } else { x };
                        phys.y = if flags & 0x02 != 0 { phys.y + y } else { y };
                        phys.z = if flags & 0x04 != 0 { phys.z + z } else { z };
                        phys.yaw = if flags & 0x08 != 0 { phys.yaw + yaw } else { yaw };
                        phys.pitch = if flags & 0x10 != 0 { phys.pitch + pitch } else { pitch };
                        phys.vx = 0.0;
                        phys.vy = 0.0;
                        phys.vz = 0.0;
                        phys.on_ground = false;
                        has_pos = true;
                        ready = world.read().unwrap().has_chunk_at(phys.x, phys.z);
                        sync_state(&phys, hp, ready);

                        if let Err(e) = writer.send_teleport_confirm(teleport_id).await {
                            let _ = ev_tx.try_send(BotEvent::Disconnected(e.to_string()));
                            break;
                        }
                        if ready {
                            if !sent_loaded {
                                let _ = writer.send_player_loaded().await;
                                sent_loaded = true;
                            }
                            let _ = ev_tx.try_send(BotEvent::Spawned { x: phys.x, y: phys.y, z: phys.z });
                        }
                    }
                    ServerEvent::RawChunk { cx, cz, data, num_sections } => {
                        if chunks.loaded.insert((cx, cz)) {
                            let cached = world.write().unwrap().retain_chunk(cx, cz);
                            if !cached {
                                match chunk::parse_map_chunk_body(&mut data.as_slice(), num_sections) {
                                    Ok(sections) => world.write().unwrap().insert_chunk(cx, cz, Chunk::from_raw(sections)),
                                    Err(e) => {
                                        let _ = ev_tx.try_send(BotEvent::Disconnected(e.to_string()));
                                        break;
                                    }
                                }
                            }
                        }
                        if has_pos && !ready && world.read().unwrap().has_chunk_at(phys.x, phys.z) {
                            ready = true;
                            sync_state(&phys, hp, ready);
                            if !sent_loaded {
                                let _ = writer.send_player_loaded().await;
                                sent_loaded = true;
                            }
                            let _ = ev_tx.try_send(BotEvent::Spawned { x: phys.x, y: phys.y, z: phys.z });
                        }
                    }
                    ServerEvent::UnloadChunk { cx, cz } => {
                        if chunks.loaded.remove(&(cx, cz)) {
                            world.write().unwrap().release_chunk(cx, cz);
                        }
                    }
                    ServerEvent::BlockChange { x, y, z, solid } => {
                        world.write().unwrap().set_block(x, y, z, solid);
                    }
                    ServerEvent::MultiBlockChange { changes } => {
                        let mut w = world.write().unwrap();
                        for (x, y, z, solid) in changes {
                            w.set_block(x, y, z, solid);
                        }
                    }
                    ServerEvent::ChunkBatchFinished => {
                        let _ = writer.send_chunk_batch_received(20.0).await;
                    }
                    ServerEvent::KeepAlive(id) => {
                        let _ = writer.send_keep_alive(id).await;
                    }
                    ServerEvent::Ping(id) => {
                        let _ = writer.send_pong(id).await;
                    }
                    ServerEvent::Health(new_hp) => {
                        hp = new_hp;
                        sync_state(&phys, hp, ready);
                        let _ = ev_tx.try_send(BotEvent::Health(hp));
                        if hp <= 0.0 {
                            goto_target = None;
                            input = MoveInput::default();
                            ready = false;
                            has_pos = false;
                            let _ = ev_tx.try_send(BotEvent::Died);
                        }
                    }
                    ServerEvent::Chat { sender, text } => {
                        let _ = ev_tx.try_send(BotEvent::Chat { sender, text });
                    }
                    ServerEvent::StartConfiguration => {
                        chunks.release_all();
                        goto_target = None;
                        input = MoveInput::default();
                        has_pos = false;
                        ready = false;
                        sent_loaded = false;
                        sync_state(&phys, hp, ready);
                        if let Err(e) = r.reconfigure(&mut writer).await {
                            let _ = ev_tx.try_send(BotEvent::Disconnected(e.to_string()));
                            break;
                        }
                    }
                    ServerEvent::Disconnect(reason) => {
                        let _ = ev_tx.try_send(BotEvent::Disconnected(reason));
                        break;
                    }
                    ServerEvent::Ignored => {}
                }

                read_fut = Box::pin(r.into_next_event());
            }

            _ = tick_interval.tick() => {
                if ready {
                    let prev_x = phys.x;
                    let prev_y = phys.y;
                    let prev_z = phys.z;
                    let prev_yaw = phys.yaw;
                    let prev_pitch = phys.pitch;
                    let prev_ground = phys.on_ground;

                    if let Some((tx, tz)) = goto_target {
                        let dx = tx - phys.x;
                        let dz = tz - phys.z;
                        if dx.hypot(dz) < 0.25 {
                            goto_target = None;
                            input = MoveInput::default();
                            let _ = ev_tx.try_send(BotEvent::Arrived { x: phys.x, z: phys.z });
                        } else {
                            phys.yaw = (-dx).atan2(dz).to_degrees() as f32;
                            input = MoveInput { forward: 1.0, strafe: 0.0 };
                        }
                    }

                    {
                        let w = world.read().unwrap();
                        phys.tick(&w, input);
                    }

                    // Auto-jump over 1-block ledges while walking toward a target
                    if goto_target.is_some() && phys.on_ground && (phys.x - prev_x).hypot(phys.z - prev_z) < 0.02 {
                        phys.jump();
                    }

                    sync_state(&phys, hp, ready);

                    let pos_changed = (phys.x - prev_x).abs() > 1e-6
                        || (phys.y - prev_y).abs() > 1e-6
                        || (phys.z - prev_z).abs() > 1e-6
                        || phys.on_ground != prev_ground;
                    let rot_changed = (phys.yaw - prev_yaw).abs() > 1e-4
                        || (phys.pitch - prev_pitch).abs() > 1e-4;

                    ticks_since_pos += 1;
                    let send_res = if (pos_changed || ticks_since_pos >= 20) && rot_changed {
                        ticks_since_pos = 0;
                        writer.send_position_look(phys.x, phys.y, phys.z, phys.yaw, phys.pitch, phys.on_ground).await
                    } else if pos_changed || ticks_since_pos >= 20 {
                        ticks_since_pos = 0;
                        writer.send_position(phys.x, phys.y, phys.z, phys.on_ground).await
                    } else if rot_changed {
                        writer.send_look(phys.yaw, phys.pitch, phys.on_ground).await
                    } else {
                        writer.send_flying(phys.on_ground).await
                    };

                    if send_res.is_err() || writer.send_tick_end().await.is_err() {
                        let _ = ev_tx.try_send(BotEvent::Disconnected("write failed".into()));
                        break;
                    }
                }
            }

            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(BotCommand::Chat(msg)) => { let _ = writer.send_chat(&msg).await; }
                    Some(BotCommand::Jump) => { phys.jump(); }
                    Some(BotCommand::Look { yaw, pitch }) => {
                        phys.yaw = yaw;
                        phys.pitch = pitch.clamp(-90.0, 90.0);
                    }
                    Some(BotCommand::LookAt { x, y, z }) => { phys.look_at(x, y, z); }
                    Some(BotCommand::SetMove(m)) => {
                        goto_target = None;
                        input = m;
                    }
                    Some(BotCommand::Goto { x, z }) => { goto_target = Some((x, z)); }
                    Some(BotCommand::Stop) => {
                        goto_target = None;
                        input = MoveInput::default();
                    }
                    Some(BotCommand::Respawn) => { let _ = writer.send_respawn().await; }
                    Some(BotCommand::Disconnect) | None => break,
                }
            }
        }
    }
}
