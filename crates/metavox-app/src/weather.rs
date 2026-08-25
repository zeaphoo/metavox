//! MC's `ServerLevel` weather system — exact timer ranges and interpolation.

use rand::Rng;

pub struct WeatherState {
    pub raining: bool,
    pub thundering: bool,
    pub rain_time: i32,
    pub thunder_time: i32,
    pub rain_level: f32,
    pub o_rain_level: f32,
    pub thunder_level: f32,
    pub o_thunder_level: f32,
}

impl WeatherState {
    pub fn new(rng: &mut impl Rng) -> Self {
        Self {
            raining: false,
            thundering: false,
            rain_time: rng.gen_range(12000..=168000),
            thunder_time: rng.gen_range(12000..=168000),
            rain_level: 0.0,
            o_rain_level: 0.0,
            thunder_level: 0.0,
            o_thunder_level: 0.0,
        }
    }

    /// MC's `ServerLevel.tickWeather()` — called once per tick.
    pub fn tick(&mut self, rng: &mut impl Rng) {
        self.o_rain_level = self.rain_level;
        self.o_thunder_level = self.thunder_level;

        self.rain_time -= 1;
        if self.rain_time <= 0 {
            self.raining = !self.raining;
            self.rain_time = if self.raining {
                rng.gen_range(12000..=24000)
            } else {
                rng.gen_range(12000..=168000)
            };
            if !self.raining {
                self.thundering = false;
            }
        }

        self.thunder_time -= 1;
        if self.thunder_time <= 0 {
            if self.raining {
                self.thundering = !self.thundering;
            } else {
                self.thundering = false;
            }
            self.thunder_time = if self.thundering {
                rng.gen_range(3600..=15600)
            } else {
                rng.gen_range(12000..=168000)
            };
        }

        self.rain_level += if self.raining { 0.01 } else { -0.01 };
        self.rain_level = self.rain_level.clamp(0.0, 1.0);

        self.thunder_level += if self.thundering { 0.01 } else { -0.01 };
        self.thunder_level = self.thunder_level.clamp(0.0, 1.0);
    }

    pub fn set_clear(&mut self, duration: i32, rng: &mut impl Rng) {
        self.raining = false;
        self.thundering = false;
        self.rain_time = duration;
        self.thunder_time = rng.gen_range(12000..=168000);
    }

    pub fn set_rain(&mut self, duration: i32, rng: &mut impl Rng) {
        self.raining = true;
        self.thundering = false;
        self.rain_time = duration;
        self.thunder_time = rng.gen_range(12000..=168000);
    }

    pub fn set_thunder(&mut self, duration: i32, rng: &mut impl Rng) {
        self.raining = true;
        self.thundering = true;
        self.rain_time = duration.max(rng.gen_range(12000..=24000));
        self.thunder_time = duration;
    }

    /// MC `ServerLevel.resetWeatherCycle()` — called when the night is skipped
    /// (`ADVANCE_WEATHER` rule) while it is raining.
    pub fn reset_cycle(&mut self) {
        self.raining = false;
        self.thundering = false;
        self.rain_time = 0;
        self.thunder_time = 0;
    }
}
