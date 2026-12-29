//! Names for levels that have none yet. Anything is better than Untitled 7.

use crate::chance;

const FIRST: [&str; 24] = [
    "Brave", "Sleepy", "Crooked", "Hasty", "Wobbly", "Secret", "Second", "Polite", "Thirsty", "Upside-down", "Reluctant", "Moonlit", "Borrowed", "Stubborn", "Dizzy",
    "Quiet", "Lopsided", "Ticklish", "Unlikely", "Runaway", "Forgotten", "Slippery", "Cheerful", "Spare",
];
const LAST: [&str; 24] = [
    "Hill", "Staircase", "Shortcut", "Canter", "Meadow", "Ravine", "Horn", "Gallop", "Detour", "Teapot", "Bridge", "Parade", "Puddle", "Chimney", "Orchard", "Tumble",
    "Postcard", "Ladder", "Picnic", "Hoofbeat", "Cloud", "Errand", "Lookout", "Sock",
];

/// One of a few hundred. The same number gives the same name.
pub fn a_name(mut seed: u32) -> String {
    let mut pick = |from: &[&'static str; 24]| from[(chance::roll(&mut seed) * 24.0) as usize % 24];
    format!("{} {}", pick(&FIRST), pick(&LAST))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_differ_and_fit() {
        let all: std::collections::BTreeSet<String> = (0..400).map(|n| a_name(n * 7919)).collect();
        assert!(all.len() > 200, "{}", all.len());
        assert!(all.iter().all(|n| n.len() <= super::super::plan::NAME_LONG));
    }
}
