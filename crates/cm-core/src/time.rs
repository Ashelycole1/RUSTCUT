//! Exact rational time. The model never stores `f64` seconds: every time
//! and duration is a reduced fraction of a second, so edits never drift.

use schemars::JsonSchema;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Mul, Neg, Sub};

/// A reduced fraction of seconds. `den` is always positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i64,
    den: i64,
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

impl Rational {
    /// Zero seconds.
    pub const ZERO: Rational = Rational { num: 0, den: 1 };

    /// Build a reduced fraction. Panics if `den == 0`.
    pub fn new(num: i64, den: i64) -> Self {
        assert!(den != 0, "Rational denominator must not be zero");
        Self::from_i128(num as i128, den as i128)
    }

    fn from_i128(num: i128, den: i128) -> Self {
        let (mut n, mut d) = (num, den);
        if d < 0 {
            n = -n;
            d = -d;
        }
        let g = gcd(n, d).max(1);
        n /= g;
        d /= g;
        // Keep values in range: approximate if a pathological fraction overflows.
        while n.abs() > i64::MAX as i128 || d > i64::MAX as i128 {
            n /= 2;
            d /= 2;
        }
        Rational {
            num: n as i64,
            den: d.max(1) as i64,
        }
    }

    /// Whole seconds.
    pub fn from_secs(s: i64) -> Self {
        Rational::new(s, 1)
    }

    /// Frame `n` at rate `fps`.
    pub fn from_frames(n: i64, fps: Rational) -> Self {
        Rational::new(n, 1) * fps.recip()
    }

    /// Convert an `f64` second value at the edge of the system (agent or user input),
    /// snapped to the nearest millisecond-of-a-frame-friendly grid (1/48000 s).
    pub fn from_secs_f64(s: f64) -> Self {
        let den = 48_000i64;
        Rational::new((s * den as f64).round() as i64, den)
    }

    /// Snap to the nearest frame boundary at `fps`.
    pub fn snap_to_frame(self, fps: Rational) -> Self {
        let frames = (self * fps).round_i64();
        Rational::from_frames(frames, fps)
    }

    /// Frame index (floor) at `fps`.
    pub fn to_frames(self, fps: Rational) -> i64 {
        (self * fps).floor_i64()
    }

    pub fn num(&self) -> i64 {
        self.num
    }
    pub fn den(&self) -> i64 {
        self.den
    }
    pub fn is_zero(&self) -> bool {
        self.num == 0
    }
    pub fn is_positive(&self) -> bool {
        self.num > 0
    }
    pub fn is_negative(&self) -> bool {
        self.num < 0
    }
    pub fn recip(self) -> Self {
        Rational::from_i128(self.den as i128, self.num as i128)
    }
    pub fn abs(self) -> Self {
        Rational {
            num: self.num.abs(),
            den: self.den,
        }
    }
    pub fn floor_i64(self) -> i64 {
        self.num.div_euclid(self.den)
    }
    pub fn round_i64(self) -> i64 {
        let twice = (2 * self.num as i128 + self.den as i128).div_euclid(2 * self.den as i128);
        twice as i64
    }
    /// Lossy conversion for display and for FFmpeg argument strings.
    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    pub fn min(self, o: Self) -> Self {
        if self <= o {
            self
        } else {
            o
        }
    }
    pub fn max(self, o: Self) -> Self {
        if self >= o {
            self
        } else {
            o
        }
    }
    /// Seconds with 6 decimals, the format FFmpeg filters accept.
    pub fn ff(self) -> String {
        let s = format!("{:.6}", self.as_f64());
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" {
            "0".into()
        } else {
            s.to_string()
        }
    }
    /// Human timecode `HH:MM:SS.mmm`.
    pub fn timecode(self) -> String {
        let ms = (self * Rational::from_secs(1000)).round_i64().max(0);
        format!(
            "{:02}:{:02}:{:02}.{:03}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60,
            ms % 1000
        )
    }
}

impl Default for Rational {
    fn default() -> Self {
        Rational::ZERO
    }
}

impl Add for Rational {
    type Output = Rational;
    fn add(self, o: Self) -> Self {
        Rational::from_i128(
            self.num as i128 * o.den as i128 + o.num as i128 * self.den as i128,
            self.den as i128 * o.den as i128,
        )
    }
}
impl Sub for Rational {
    type Output = Rational;
    fn sub(self, o: Self) -> Self {
        self + (-o)
    }
}
impl Neg for Rational {
    type Output = Rational;
    fn neg(self) -> Self {
        Rational {
            num: -self.num,
            den: self.den,
        }
    }
}
impl Mul for Rational {
    type Output = Rational;
    fn mul(self, o: Self) -> Self {
        Rational::from_i128(
            self.num as i128 * o.num as i128,
            self.den as i128 * o.den as i128,
        )
    }
}
impl PartialOrd for Rational {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Rational {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.num as i128 * o.den as i128).cmp(&(o.num as i128 * self.den as i128))
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

impl std::str::FromStr for Rational {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if let Some((n, d)) = s.split_once('/') {
            let n: i64 = n
                .trim()
                .parse()
                .map_err(|_| format!("bad numerator in '{s}'"))?;
            let d: i64 = d
                .trim()
                .parse()
                .map_err(|_| format!("bad denominator in '{s}'"))?;
            if d == 0 {
                return Err(format!("zero denominator in '{s}'"));
            }
            Ok(Rational::new(n, d))
        } else if let Ok(i) = s.parse::<i64>() {
            Ok(Rational::from_secs(i))
        } else {
            let f: f64 = s.parse().map_err(|_| {
                format!("'{s}' is not a time (use seconds like 1.5 or a fraction like 1001/30000)")
            })?;
            if !f.is_finite() {
                return Err(format!("'{s}' is not finite"));
            }
            Ok(Rational::from_secs_f64(f))
        }
    }
}

/// Serialized as `"num/den"` (or `"n"` for whole seconds) so files stay exact.
impl Serialize for Rational {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// Accepts `"num/den"`, `"1.5"`, or a JSON number of seconds.
impl<'de> Deserialize<'de> for Rational {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl de::Visitor<'_> for V {
            type Value = Rational;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("seconds as a number, or a fraction string like \"1001/30000\"")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Rational, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Rational, E> {
                Ok(Rational::from_secs(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Rational, E> {
                Ok(Rational::from_secs(v as i64))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Rational, E> {
                if !v.is_finite() {
                    return Err(E::custom("time must be finite"));
                }
                Ok(Rational::from_secs_f64(v))
            }
        }
        d.deserialize_any(V)
    }
}

impl JsonSchema for Rational {
    fn schema_name() -> String {
        "Time".into()
    }
    fn json_schema(_: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        serde_json::from_value(serde_json::json!({
            "description": "Time in seconds: a number (1.5) or an exact fraction string (\"1001/30000\").",
            "oneOf": [{"type": "number"}, {"type": "string", "pattern": "^-?\\d+(\\.\\d+)?(/\\d+)?$"}]
        }))
        .expect("static schema")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn reduces_and_orders() {
        assert_eq!(Rational::new(2, 4), Rational::new(1, 2));
        assert_eq!(Rational::new(1, -2), Rational::new(-1, 2));
        assert!(Rational::new(1, 3) < Rational::new(1, 2));
        assert_eq!(
            Rational::new(1, 3) + Rational::new(1, 6),
            Rational::new(1, 2)
        );
    }

    #[test]
    fn ntsc_frames_are_exact() {
        let fps = Rational::new(30000, 1001);
        let t = Rational::from_frames(30000, fps);
        assert_eq!(t, Rational::from_secs(1001));
        assert_eq!(t.to_frames(fps), 30000);
    }

    #[test]
    fn parses_and_serializes() {
        let r: Rational = serde_json::from_str("\"1001/30000\"").unwrap();
        assert_eq!(r, Rational::new(1001, 30000));
        let r: Rational = serde_json::from_str("1.5").unwrap();
        assert_eq!(r, Rational::new(3, 2));
        assert_eq!(
            serde_json::to_string(&Rational::new(3, 2)).unwrap(),
            "\"3/2\""
        );
        assert_eq!(Rational::new(3, 2).ff(), "1.5");
        assert_eq!(Rational::new(3661500, 1000).timecode(), "01:01:01.500");
    }

    proptest! {
        #[test]
        fn add_sub_roundtrip(a in -1_000_000i64..1_000_000, b in 1i64..100_000, c in -1_000_000i64..1_000_000, d in 1i64..100_000) {
            let x = Rational::new(a, b);
            let y = Rational::new(c, d);
            prop_assert_eq!(x + y - y, x);
        }

        #[test]
        fn serde_roundtrip(a in -1_000_000i64..1_000_000, b in 1i64..100_000) {
            let x = Rational::new(a, b);
            let s = serde_json::to_string(&x).unwrap();
            let y: Rational = serde_json::from_str(&s).unwrap();
            prop_assert_eq!(x, y);
        }
    }
}
