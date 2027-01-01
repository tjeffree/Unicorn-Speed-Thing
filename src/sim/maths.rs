//! Sines and the like, the same to the last digit on every computer.
//!
//! The standard library leaves these to the system. Some come from a file that is part of Windows, and others from the
//! processor, and neither promises more than to be very nearly right. For a picture that will do. But a recorded run is
//! played again on other computers, where it has to get to the goal on the very same tick, and a last digit that is
//! different on a lantern's rope is another flight. So nothing in the rules may use the standard ones, and a test sees to
//! that. Adding, multiplying, dividing and square roots are exact everywhere, and need no help.
//!
//! What is used instead is ordinary arithmetic, and its version is fixed in `Cargo.toml`. Another version may be another
//! last digit, so changing it is changing the rules.

pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}

pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// If any digit of these is ever different, so are the runs people have recorded.
    #[test]
    fn every_digit_is_as_it_was() {
        let mut sum = 0xcbf2_9ce4_8422_2325u64;
        let mut add = |x: f64| sum = (sum ^ x.to_bits()).wrapping_mul(0x0100_0000_01b3);
        for i in -4000..=4000 {
            let x = i as f64 * 0.001_237;
            [sin(x), cos(x), acos(i as f64 / 4000.0), atan2(x, 0.77), atan2(0.31, x)].into_iter().for_each(&mut add);
            assert!((sin(x) - x.sin()).abs() < 1e-15 && (cos(x) - x.cos()).abs() < 1e-15);
        }
        assert_eq!(sum, SUM, "it is now {sum:#x}");
    }

    const SUM: u64 = 0xd33_1f2a_4ae9_61e5;

    /// Everything the rules are made of, read as text. What is only for bots and tools may do as it likes.
    #[test]
    fn the_rules_use_no_others() {
        for file in ["body.rs", "collide.rs", "finish.rs", "gadgets.rs", "level.rs", "mod.rs", "mods.rs", "player.rs", "player/sky.rs", "player/tricks.rs", "player/water.rs", "tape.rs"] {
            let text = std::fs::read_to_string(format!("src/sim/{file}")).unwrap();
            let rules = text.split("#[cfg(test)]").next().unwrap();
            for f in ["sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "powf", "powi", "exp", "exp2", "ln", "log", "log2", "log10", "hypot", "cbrt", "sinh", "cosh", "tanh", "mul_add"] {
                assert!(!rules.contains(&format!(".{f}(")), "{file} uses .{f}(), which is not the same everywhere: see src/sim/maths.rs");
            }
        }
    }
}
