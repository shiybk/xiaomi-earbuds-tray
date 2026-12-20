#[inline]
pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    let u = 1.0 - t;
    1.0 - u * u * u
}

#[inline]
pub fn ease_out_back(t: f32, s: f32) -> f32 {
    let t = clamp01(t) - 1.0;
    1.0 + t * t * ((s + 1.0) * t + s)
}

/// Second-order spring integrator for crisp Apple-like motion.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            stiffness,
            damping,
        }
    }

    pub fn snap(&mut self, value: f32) {
        self.pos = value;
        self.target = value;
        self.vel = 0.0;
    }

    pub fn is_active(&self) -> bool {
        (self.target - self.pos).abs() > 0.0015 || self.vel.abs() > 0.005
    }

    /// Advance spring by `dt` seconds. Returns true if still animating.
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        // Sub-step twice for numerical stability at high stiffness
        let h = dt * 0.5;
        for _ in 0..2 {
            let force = (self.target - self.pos) * self.stiffness;
            let accel = force - self.vel * self.damping;
            self.vel += accel * h;
            self.pos += self.vel * h;
        }
        if !self.is_active() {
            self.pos = self.target;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }
}
