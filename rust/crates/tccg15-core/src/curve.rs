//! Fan curves: model, validation, interpolation, hysteresis and presets.

pub const TEMP_MIN_C: i32 = 20;
pub const TEMP_MAX_C: i32 = 105;
pub const SPEED_MIN: i32 = 0;
pub const SPEED_MAX: i32 = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CurvePoint {
    pub temp_c: i32,
    pub speed: i32,
}

impl CurvePoint {
    pub const fn new(temp_c: i32, speed: i32) -> Self {
        Self { temp_c, speed }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FanCurve {
    pub name: String,
    pub points: Vec<CurvePoint>,
    pub hysteresis_c: i32,
    pub min_speed: i32,
    pub max_speed: i32,
}

impl FanCurve {
    pub fn new(name: &str, points: &[CurvePoint]) -> Self {
        Self::with_limits(name, points, 3, SPEED_MIN, SPEED_MAX)
    }

    pub fn with_limits(
        name: &str,
        points: &[CurvePoint],
        hysteresis_c: i32,
        min_speed: i32,
        max_speed: i32,
    ) -> Self {
        let lo = min_speed.clamp(0, 255);
        let hi = max_speed.clamp(0, 255);
        let (min_speed, max_speed) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        Self {
            name: name.to_string(),
            points: normalize_points(points),
            hysteresis_c: hysteresis_c.clamp(0, 15),
            min_speed,
            max_speed,
        }
    }

    /// Clamp each point into range, sort by temperature and let later
    /// duplicates of a temperature win.
    pub fn normalize_points(points: &[CurvePoint]) -> Vec<CurvePoint> {
        normalize_points(points)
    }

    pub fn validate(points: &[CurvePoint], min_speed: i32, max_speed: i32) -> Result<(), String> {
        if points.len() < 2 {
            return Err("曲线至少需要 2 个节点。".to_string());
        }
        for p in points {
            if p.temp_c < TEMP_MIN_C || p.temp_c > TEMP_MAX_C {
                return Err(format!(
                    "温度 {} ℃ 超出范围 {}..{}。",
                    p.temp_c, TEMP_MIN_C, TEMP_MAX_C
                ));
            }
        }
        for p in points {
            if p.speed < SPEED_MIN || p.speed > SPEED_MAX {
                return Err(format!("转速 {} 超出 0..255。", p.speed));
            }
        }
        for p in points {
            if p.speed < min_speed || p.speed > max_speed {
                return Err(format!(
                    "转速 {} 超出允许区间 {}..{}。",
                    p.speed, min_speed, max_speed
                ));
            }
        }
        // Temperature order is deliberately not validated here. The editor
        // preserves the user's point order, while `FanCurve::new` sorts and
        // de-duplicates for interpolation so the hardware map stays defined.
        Ok(())
    }
}

fn normalize_points(points: &[CurvePoint]) -> Vec<CurvePoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<CurvePoint> = points
        .iter()
        .map(|p| CurvePoint {
            temp_c: p.temp_c.clamp(TEMP_MIN_C, TEMP_MAX_C),
            speed: p.speed.clamp(SPEED_MIN, SPEED_MAX),
        })
        .collect();
    out.sort_by_key(|p| p.temp_c);
    // Later duplicates replace earlier ones.
    let mut dedup: Vec<CurvePoint> = Vec::with_capacity(out.len());
    for p in out {
        if let Some(last) = dedup.last_mut() {
            if last.temp_c == p.temp_c {
                *last = p;
                continue;
            }
        }
        dedup.push(p);
    }
    dedup
}

pub struct CurveEvaluator {
    pub curve: FanCurve,
    last_speed: i32,
    last_temp: Option<i32>,
}

impl CurveEvaluator {
    pub fn new(curve: FanCurve, initial_speed: i32) -> Self {
        let last_speed = initial_speed.clamp(curve.min_speed, curve.max_speed);
        Self {
            curve,
            last_speed,
            last_temp: None,
        }
    }

    pub fn last_speed(&self) -> i32 {
        self.last_speed
    }

    /// Interpolate without touching hysteresis state.
    pub fn interpolate(&self, temp_c: i32) -> i32 {
        let pts = &self.curve.points;
        if pts.is_empty() {
            return self.curve.min_speed;
        }
        let clamp = |v: i32| v.clamp(self.curve.min_speed, self.curve.max_speed);
        if temp_c <= pts[0].temp_c {
            return clamp(pts[0].speed);
        }
        let last = pts[pts.len() - 1];
        if temp_c >= last.temp_c {
            return clamp(last.speed);
        }
        for i in 1..pts.len() {
            let lo = pts[i - 1];
            let hi = pts[i];
            if temp_c > hi.temp_c {
                continue;
            }
            let span = hi.temp_c - lo.temp_c;
            if span <= 0 {
                return clamp(hi.speed);
            }
            let t = (temp_c - lo.temp_c) as f64 / span as f64;
            let value = lo.speed as f64 + (hi.speed - lo.speed) as f64 * t;
            // MidpointRounding.AwayFromZero
            let rounded = if value >= 0.0 {
                (value + 0.5).floor() as i32
            } else {
                (value - 0.5).ceil() as i32
            };
            return clamp(rounded);
        }
        clamp(last.speed)
    }

    pub fn evaluate(&mut self, temp_c: i32) -> i32 {
        let target = self.interpolate(temp_c);
        if target >= self.last_speed {
            self.last_speed = target;
            self.last_temp = Some(temp_c);
            return self.last_speed;
        }
        if let Some(prev) = self.last_temp {
            if temp_c > prev - self.curve.hysteresis_c {
                return self.last_speed;
            }
        }
        self.last_speed = target;
        self.last_temp = Some(temp_c);
        self.last_speed
    }
}

pub const PRESET_QUIET: &str = "静音";
pub const PRESET_BALANCED: &str = "均衡";
pub const PRESET_PERFORMANCE: &str = "性能";
pub const PRESET_NAMES: [&str; 3] = [PRESET_QUIET, PRESET_BALANCED, PRESET_PERFORMANCE];

pub fn preset(name: &str) -> FanCurve {
    match name {
        PRESET_QUIET => FanCurve::new(
            PRESET_QUIET,
            &[
                CurvePoint::new(40, 0),
                CurvePoint::new(55, 40),
                CurvePoint::new(70, 110),
                CurvePoint::new(80, 170),
                CurvePoint::new(90, 230),
                CurvePoint::new(95, 255),
            ],
        ),
        PRESET_PERFORMANCE => FanCurve::new(
            PRESET_PERFORMANCE,
            &[
                CurvePoint::new(40, 120),
                CurvePoint::new(50, 160),
                CurvePoint::new(65, 200),
                CurvePoint::new(75, 230),
                CurvePoint::new(85, 255),
                CurvePoint::new(95, 255),
            ],
        ),
        _ => FanCurve::new(
            PRESET_BALANCED,
            &[
                CurvePoint::new(40, 40),
                CurvePoint::new(55, 90),
                CurvePoint::new(70, 150),
                CurvePoint::new(80, 200),
                CurvePoint::new(90, 240),
                CurvePoint::new(95, 255),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sorts_and_dedups() {
        let pts = normalize_points(&[
            CurvePoint::new(70, 120),
            CurvePoint::new(40, 10),
            CurvePoint::new(70, 130),
        ]);
        assert_eq!(pts, vec![CurvePoint::new(40, 10), CurvePoint::new(70, 130)]);
    }

    #[test]
    fn interpolation_and_hysteresis() {
        let mut ev = CurveEvaluator::new(preset(PRESET_BALANCED), 0);
        assert_eq!(ev.evaluate(70), 150);
        assert_eq!(ev.evaluate(69), 150);
        assert_eq!(ev.evaluate(66), 134);
        assert_eq!(ev.evaluate(60), 110);
    }

    #[test]
    fn presets_validate_and_monotonic() {
        for name in PRESET_NAMES {
            let c = preset(name);
            assert!(FanCurve::validate(&c.points, 0, 255).is_ok());
            let ev = CurveEvaluator::new(c, 0);
            let mut last = -1;
            for t in 30..=99 {
                let v = ev.interpolate(t);
                assert!(v >= last, "{name} not monotonic at {t}");
                last = v;
            }
        }
    }

    #[test]
    fn validation_messages() {
        assert_eq!(
            FanCurve::validate(&[CurvePoint::new(40, 10)], 0, 255),
            Err("曲线至少需要 2 个节点。".to_string())
        );
        assert_eq!(
            FanCurve::validate(&[CurvePoint::new(10, 10), CurvePoint::new(40, 20)], 0, 255),
            Err("温度 10 ℃ 超出范围 20..105。".to_string())
        );
    }

    #[test]
    fn validate_accepts_non_increasing_and_duplicate_temperatures() {
        let pts = [
            CurvePoint::new(70, 120),
            CurvePoint::new(50, 20),
            CurvePoint::new(70, 160),
        ];
        assert!(FanCurve::validate(&pts, 0, 255).is_ok());
        // The engine curve is still a well-defined sorted function.
        let curve = FanCurve::new("unordered", &pts);
        assert_eq!(
            curve.points,
            vec![CurvePoint::new(50, 20), CurvePoint::new(70, 160)]
        );
        let ev = CurveEvaluator::new(curve, 0);
        assert_eq!(ev.interpolate(60), 90);
    }
}
