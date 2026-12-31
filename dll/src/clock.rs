//! The display's pictures against the game's steps, in milliseconds.

pub struct Clock {
    start: std::time::Instant,
    /// Evened out: one picture after the other, a refresh apart.
    now: f64,
    every: f64,
    /// When the last step was due, and how long one is.
    step: f64,
    long: f64,
    /// For test runs: pictures since it was told, the longest time between two, the last one's.
    count: (u32, f64, f64, f64),
}

impl Clock {
    pub fn new() -> Clock {
        Clock { start: std::time::Instant::now(), now: 0.0, every: 16.7, step: 0.0, long: 48.0, count: (0, 0.0, 0.0, 0.0) }
    }
    /// A picture was shown.
    pub fn tick(&mut self) {
        let real = self.start.elapsed().as_secs_f64() * 1000.0;
        let guess = self.now + self.every;
        if (real - guess).abs() > 25.0 {
            self.now = real;
        } else {
            self.every += (real - guess) * 0.02;
            self.now = guess + (real - guess) * 0.1;
        }
        let (n, most, last, first) = self.count;
        self.count = (n + 1, if n > 0 { most.max(real - last) } else { 0.0 }, real, if n > 0 { first } else { real });
    }
    /// The game has made a step.
    pub fn next_step(&mut self, long: f64) {
        self.step += self.long;
        self.long = long;
        if (self.now - self.step).abs() > 2.0 * long {
            self.step = self.now;
        }
    }
    /// How far the way to the current step has gone (from 1 on: time for the next).
    pub fn part(&self) -> f64 {
        (self.now - self.step) / self.long
    }
    pub fn told(&mut self) -> String {
        let (n, most, last, first) = std::mem::take(&mut self.count);
        format!("{:.1} pictures a second, at most {most:.1} ms apart", (n.max(1) - 1) as f64 * 1000.0 / (last - first).max(1.0))
    }
}
