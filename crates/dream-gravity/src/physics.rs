use crate::world::World;

#[derive(Default, Debug, Clone, Copy)]
pub struct MoveInput {
    pub forward: f32,
    pub strafe: f32,
}

#[derive(Default, Debug, Clone)]
pub struct PhysicsState {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub on_ground: bool,
}

impl PhysicsState {
    const HALF_W: f64 = 0.3;
    const HEIGHT: f64 = 1.8;

    pub fn jump(&mut self) -> bool {
        if self.on_ground {
            self.vy = 0.42;
            self.on_ground = false;
            true
        } else {
            false
        }
    }

    pub fn look_at(&mut self, tx: f64, ty: f64, tz: f64) {
        let dx = tx - self.x;
        let dy = ty - (self.y + 1.62); // player eye height
        let dz = tz - self.z;
        let horiz = (dx * dx + dz * dz).sqrt();
        self.yaw = (-dx).atan2(dz).to_degrees() as f32;
        self.pitch = (-dy).atan2(horiz).to_degrees().clamp(-90.0, 90.0) as f32;
    }

    fn ground_at(world: &World, x: f64, by: i32, z: f64) -> bool {
        let min_bx = (x - Self::HALF_W + 1e-6).floor() as i32;
        let max_bx = (x + Self::HALF_W - 1e-6).floor() as i32;
        let min_bz = (z - Self::HALF_W + 1e-6).floor() as i32;
        let max_bz = (z + Self::HALF_W - 1e-6).floor() as i32;

        for bx in min_bx..=max_bx {
            for bz in min_bz..=max_bz {
                if world.is_solid(bx, by, bz) {
                    return true;
                }
            }
        }
        false
    }

    fn collides(world: &World, x: f64, y: f64, z: f64) -> bool {
        let min_bx = (x - Self::HALF_W + 1e-6).floor() as i32;
        let max_bx = (x + Self::HALF_W - 1e-6).floor() as i32;
        let min_by = (y + 1e-6).floor() as i32;
        let max_by = (y + Self::HEIGHT - 1e-6).floor() as i32;
        let min_bz = (z - Self::HALF_W + 1e-6).floor() as i32;
        let max_bz = (z + Self::HALF_W - 1e-6).floor() as i32;

        for bx in min_bx..=max_bx {
            for by in min_by..=max_by {
                for bz in min_bz..=max_bz {
                    if world.is_solid(bx, by, bz) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn tick(&mut self, world: &World, input: MoveInput) {
        let mut fwd = input.forward.clamp(-1.0, 1.0) as f64;
        let mut strafe = input.strafe.clamp(-1.0, 1.0) as f64;
        let mag = (fwd * fwd + strafe * strafe).sqrt();
        if mag > 1.0 {
            fwd /= mag;
            strafe /= mag;
        }

        // MC yaw: 0 = +Z (south), 90 = -X (west)
        let rad = (self.yaw as f64).to_radians();
        let wish_x = strafe * rad.cos() - fwd * rad.sin();
        let wish_z = strafe * rad.sin() + fwd * rad.cos();
        let accel = if self.on_ground { 0.098 } else { 0.02 };
        self.vx += wish_x * accel;
        self.vz += wish_z * accel;

        if self.on_ground {
            if Self::ground_at(world, self.x, (self.y - 0.01).floor() as i32, self.z) {
                self.vy = 0.0;
            } else {
                self.on_ground = false;
            }
        }

        if !self.on_ground {
            self.vy = (self.vy - 0.08) * 0.98;
            let next_y = self.y + self.vy;

            if self.vy < 0.0 {
                let top = (self.y - 1e-6).floor() as i32;
                let bot = next_y.floor() as i32;
                let mut landed = false;
                for by in (bot..=top).rev() {
                    let surface = (by + 1) as f64;
                    if self.y >= surface - 1e-6 && next_y < surface && Self::ground_at(world, self.x, by, self.z) {
                        self.y = surface;
                        self.vy = 0.0;
                        self.on_ground = true;
                        landed = true;
                        break;
                    }
                }
                if !landed {
                    self.y = next_y;
                }
            } else if self.vy > 0.0 {
                if Self::collides(world, self.x, next_y, self.z) {
                    self.vy = 0.0;
                } else {
                    self.y = next_y;
                }
            }
        }

        // Resolve X and Z independently so sliding along walls works naturally
        if self.vx.abs() > 1e-6 {
            if !Self::collides(world, self.x + self.vx, self.y, self.z) {
                self.x += self.vx;
            } else {
                self.vx = 0.0;
            }
        }
        if self.vz.abs() > 1e-6 {
            if !Self::collides(world, self.x, self.y, self.z + self.vz) {
                self.z += self.vz;
            } else {
                self.vz = 0.0;
            }
        }

        if self.on_ground && !Self::ground_at(world, self.x, (self.y - 0.01).floor() as i32, self.z) {
            self.on_ground = false;
        }

        // Standard MC horizontal drag (0.91 * 0.6 on normal ground)
        let drag = if self.on_ground { 0.546 } else { 0.91 };
        self.vx *= drag;
        self.vz *= drag;
        if self.vx.abs() < 0.003 { self.vx = 0.0; }
        if self.vz.abs() < 0.003 { self.vz = 0.0; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lands_on_solid_block() {
        let mut world = World::default();
        world.set_block(0, 63, 0, true);
        let mut p = PhysicsState { x: 0.5, y: 70.0, z: 0.5, ..Default::default() };
        for _ in 0..40 {
            p.tick(&world, MoveInput::default());
        }
        assert!(p.on_ground);
        assert_eq!(p.y, 64.0);
    }

    #[test]
    fn falls_when_ground_removed() {
        let mut world = World::default();
        world.set_block(-1, 63, -1, true);
        let mut p = PhysicsState { x: -0.5, y: 64.0, z: -0.5, on_ground: true, ..Default::default() };
        p.tick(&world, MoveInput::default());
        assert!(p.on_ground);

        world.set_block(-1, 63, -1, false);
        p.tick(&world, MoveInput::default());
        assert!(!p.on_ground);
        assert!(p.y < 64.0);
    }

    #[test]
    fn walks_forward_and_stops_at_wall() {
        let mut world = World::default();
        for z in 0..=4 {
            world.set_block(0, 63, z, true);
        }
        // 2-block wall at z = 3
        world.set_block(0, 64, 3, true);
        world.set_block(0, 65, 3, true);

        let mut p = PhysicsState { x: 0.5, y: 64.0, z: 0.5, on_ground: true, ..Default::default() };
        for _ in 0..30 {
            p.tick(&world, MoveInput { forward: 1.0, strafe: 0.0 });
        }
        assert!(p.z > 2.0 && p.z <= 2.7 + 1e-6);
    }

    #[test]
    fn look_at_cardinals() {
        let mut p = PhysicsState { x: 0.0, y: 64.0, z: 0.0, ..Default::default() };
        p.look_at(0.0, 65.62, 10.0);
        assert!(p.yaw.abs() < 0.01 && p.pitch.abs() < 0.01);

        p.look_at(-10.0, 65.62, 0.0);
        assert!((p.yaw - 90.0).abs() < 0.01);
    }
}
