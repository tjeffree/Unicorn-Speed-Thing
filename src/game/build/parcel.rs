//! Groups of levels to pass on: one code for all of them, or the same code in a file.
//!
//! A group's code begins as a level's does, with `UST`, a letter and a checksum of four, so whatever [`code`] says about
//! finding one in a message goes for it too. The letter is `G`, which no version of a level's code will ever have. Games
//! from before there were groups take it for a version they do not know, and say that the code is from a newer game.
//!
//! What follows is a letter for the version of the rest, the name, how many levels there are, and then each of them: how
//! long its code is, and the code itself without its `UST`. That is left out so that nobody finds a level in there who does
//! not know what a group is, or has only part of it, and takes the first for all there is. Otherwise the codes are what they
//! are for a level by itself, whatever version they have, and each is read and proven in just the same way.
//!
//! Numbers have a fixed count of letters, the biggest first. A name is its bytes, two letters to each, after how many.

use super::code::{self, DAMAGED};
use super::plan::{NAME_LONG, Plan, one_line};
use crate::threads;

/// The version of what comes after the checksum.
const VERSION: u8 = 1;
/// The most levels in a group that is passed on, and the most letters in its code. The clipboard has room for a few more.
const MOST_LEVELS: usize = 100;
const MOST_LETTERS: usize = 2_000_000;
/// The most ticks that all their runs may take together: two hours. A run is played to see that it holds, and a code of a
/// few thousand letters could otherwise keep the game busy for minutes.
const MOST_TICKS: u64 = 2 * 60 * 60 * 240;
/// The most letters there may be in one message in the chats people use.
pub const ONE_MESSAGE: usize = 2000;

/// How many letters each number has.
const COUNT: usize = 2;
const LENGTH: usize = 4;
const BYTE: usize = 2;

const TOO_BIG: &str = "That group is too big.";
/// What to say if there is nothing in a group that may be passed on.
pub const NONE_FINISHED: &str = "Nobody has finished any of them. Finish one yourself first, and then you can pass it on.";

/// What somebody was sent.
#[derive(Debug, PartialEq)]
pub enum Parcel {
    Level(Box<Plan>),
    Group(Opened),
}

/// A group out of a code. Every level in it has been finished: its run was played here and got to the goal.
#[derive(Debug, PartialEq)]
pub struct Opened {
    /// Empty if it has none.
    pub name: String,
    pub levels: Vec<Plan>,
    pub left: Vec<Left>,
}

/// A level that did not come along, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub name: String,
    pub why: String,
}

/// A group as a code.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub code: String,
    /// How many levels are in it, and those that are not.
    pub levels: usize,
    pub left: Vec<Left>,
}

/// Names as people say them, but not more than a few.
pub fn listed<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
    const MOST: usize = 4;
    let n = names.len();
    let shown = if n > MOST { MOST - 1 } else { n };
    let mut names: Vec<String> = names.take(shown).map(String::from).collect();
    if n > shown {
        names.push(format!("{} more", n - shown));
    }
    let last = names.pop().unwrap_or_default();
    if names.is_empty() { last } else { format!("{} and {last}", names.join(", ")) }
}

/// Who was left out and why, in a sentence or two. Nothing if nobody was.
pub fn excuse(left: &[Left]) -> String {
    if left.is_empty() {
        return String::new();
    }
    let mut whys: Vec<&str> = Vec::new();
    for l in left {
        if !whys.contains(&l.why.as_str()) {
            whys.push(&l.why);
        }
    }
    format!(" Left out: {}. {}", listed(left.iter().map(|l| l.name.as_str())), whys.join(" "))
}

/// How long the runs of so many levels are together.
fn ticks<'a>(levels: impl Iterator<Item = &'a Plan>) -> u64 {
    levels.filter_map(|p| p.finish.as_ref()).map(|f| f.ticks() as u64).sum()
}

fn number(out: &mut Vec<u8>, letters: usize, n: usize) {
    let radix = code::RADIX as usize;
    out.extend((0..letters).rev().map(|i| (n / radix.pow(i as u32) % radix) as u8));
}

/// The group as one code, with the levels in it that may be passed on. Like a level, a group nobody has finished anything
/// of has none.
pub fn pack(name: &str, levels: &[&Plan]) -> Result<Packed, String> {
    if ticks(levels.iter().copied()) > MOST_TICKS {
        return Err("The runs in it take more than two hours together. Take some levels out first.".into());
    }
    let codes = threads::parallel(levels, threads::spare(), |_, p| code::share(p));
    let mut left = Vec::new();
    let mut good = Vec::new();
    for (p, c) in levels.iter().zip(codes) {
        match c {
            Ok(c) => good.push(c),
            Err(why) => left.push(Left { name: p.title().into(), why }),
        }
    }
    if good.is_empty() {
        return Err(NONE_FINISHED.into());
    }
    if good.len() > MOST_LEVELS {
        return Err(format!("No more than {MOST_LEVELS} levels can be passed on together. Take some out first."));
    }
    let name = one_line(name, NAME_LONG);
    let mut body = vec![VERSION];
    number(&mut body, COUNT, name.len());
    name.bytes().for_each(|b| number(&mut body, BYTE, b as usize));
    number(&mut body, COUNT, good.len());
    for c in &good {
        let level = &c[code::MARK.len()..];
        number(&mut body, LENGTH, level.len());
        body.extend(level.bytes().filter_map(code::number_of));
    }
    if body.len() > MOST_LETTERS {
        return Err("Together they are too long for a code. Pass them on one by one.".into());
    }
    Ok(Packed { code: code::spell(code::GROUP, &body), levels: good.len(), left })
}

/// What is left to read of a code.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (now, later) = self.0.split_at_checked(n)?;
        self.0 = later;
        Some(now)
    }

    fn number(&mut self, letters: usize) -> Option<usize> {
        Some(self.take(letters)?.iter().fold(0, |n, l| n * code::RADIX as usize + *l as usize))
    }
}

/// The name of a group and the codes of its levels. Nothing has been read of those yet.
fn unpack(body: &[u8]) -> Result<(String, Vec<String>), String> {
    if body.len() > MOST_LETTERS {
        return Err(TOO_BIG.into());
    }
    let mut rest = Rest(body);
    match rest.number(1).ok_or(DAMAGED)? {
        0 => return Err(DAMAGED.into()),
        n if n > VERSION as usize => return Err(code::NEWER.into()),
        _ => {}
    }
    let long = rest.number(COUNT).ok_or(DAMAGED)?;
    // A letter of a name takes four bytes at the most.
    if long > NAME_LONG * 4 {
        return Err(DAMAGED.into());
    }
    let bytes: Option<Vec<u8>> = (0..long).map(|_| rest.number(BYTE).and_then(|b| u8::try_from(b).ok())).collect();
    let name = String::from_utf8(bytes.ok_or(DAMAGED)?).map_err(|_| DAMAGED)?;
    let many = rest.number(COUNT).ok_or(DAMAGED)?;
    if many > MOST_LEVELS {
        return Err(TOO_BIG.into());
    }
    let mut codes = Vec::new();
    for _ in 0..many {
        let long = rest.number(LENGTH).ok_or(DAMAGED)?;
        let level = rest.take(long).ok_or(DAMAGED)?;
        codes.push(code::MARK.chars().chain(level.iter().map(|n| code::LETTERS[*n as usize] as char)).collect());
    }
    if many == 0 || !rest.0.is_empty() {
        return Err(DAMAGED.into());
    }
    Ok((one_line(&name, NAME_LONG), codes))
}

fn open(body: &[u8]) -> Result<Opened, String> {
    let (name, codes) = unpack(body)?;
    // What they claim to be, before anything is played.
    let claims = threads::parallel(&codes, threads::spare(), |_, c| code::from_code(c));
    if ticks(claims.iter().flatten()) > MOST_TICKS {
        return Err(TOO_BIG.into());
    }
    let proofs = threads::parallel(&claims, threads::spare(), |_, c| c.as_ref().map_or(Ok(()), code::proven));
    let mut opened = Opened { name, levels: Vec::new(), left: Vec::new() };
    for (i, (claim, proof)) in claims.into_iter().zip(proofs).enumerate() {
        match (claim, proof) {
            (Ok(p), Ok(())) => opened.levels.push(p),
            (Ok(p), Err(why)) => opened.left.push(Left { name: p.title().into(), why }),
            (Err(why), _) => opened.left.push(Left { name: format!("number {}", i + 1), why }),
        }
    }
    if opened.levels.is_empty() {
        return Err(format!("None of the levels in that group will do.{}", excuse(&opened.left)));
    }
    Ok(opened)
}

/// Whatever somebody was sent, wherever it is in the text: the code of a group or of a level, or a level's file.
pub fn read(text: &str) -> Result<Parcel, String> {
    match code::find(text) {
        Ok((code::GROUP, body)) => open(&body).map(Parcel::Group),
        _ => code::read(text).map(|p| Parcel::Level(Box::new(p))),
    }
}

/// The code in a file, with something for whoever opens that to see what is in it.
pub fn to_file(p: &Packed) -> String {
    let what = if p.levels == 1 { "one level".into() } else { format!("{} levels", p.levels) };
    format!("Unicorn Speed Thing: a group of {what}.\nTo play them, drop this file on the window of the game. Or copy all of it, and choose Paste a code in the level builder.\n\n{}\n", p.code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::build::plan::Tile;
    use crate::sim::Controls;
    use crate::sim::level::Material;
    use crate::sim::tape::Tape;

    fn flat(name: &str, land: Material) -> Plan {
        let mut p = Plan::fresh();
        p.name = name.into();
        p.fill((0, 19, 80, 5), Tile::flat(land));
        p
    }

    /// Flat ground, and somebody running along it.
    fn finished(name: &str, land: Material) -> Plan {
        let mut p = flat(name, land);
        let mut tape = Tape::blank(true);
        (0..3000).for_each(|_| tape.note(&Controls { x: 1.0, ..Default::default() }));
        p.finished_by(&tape).expect("nothing is in the way");
        p.tidy();
        p
    }

    fn some() -> [Plan; 3] {
        [finished("Brave Hill", Material::Rock), finished("Second Teapot", Material::Bedrock), finished("", Material::Wood)]
    }

    fn opened(text: &str) -> Opened {
        match read(text) {
            Ok(Parcel::Group(g)) => g,
            other => panic!("{other:?} is no group"),
        }
    }

    /// The numbers after the checksum.
    fn body(code: &str) -> Vec<u8> {
        code::find(code).unwrap().1
    }

    #[test]
    fn a_group_comes_back_as_it_was() {
        let all = some();
        let plans: Vec<&Plan> = all.iter().collect();
        for name in ["", "Tony's Week", "\u{1f984} \u{4f60}\u{597d}", &"\u{1f984}".repeat(NAME_LONG)] {
            let p = pack(name, &plans).unwrap();
            assert!(p.code.starts_with("USTG") && p.code.bytes().all(|b| b.is_ascii_alphanumeric()));
            assert_eq!((p.levels, p.left.len()), (3, 0));
            let lines: Vec<&str> = p.code.as_bytes().chunks(31).map(|c| std::str::from_utf8(c).unwrap()).collect();
            for text in [p.code.clone(), format!("I JUST made these: {}!", p.code), format!("> {}", lines.join("\n> ")), to_file(&p), to_file(&p).replace('\n', "\r\n")] {
                assert_eq!(opened(&text), Opened { name: name.into(), levels: all.to_vec(), left: vec![] });
            }
        }
        assert!(to_file(&pack("", &plans).unwrap()).lines().all(|l| !l.starts_with("size ")), "or old games would take it for a level");
    }

    /// Each level's code is in there just as it would be by itself, whatever version it has.
    #[test]
    fn the_codes_of_the_levels_are_what_they_always_were() {
        let all = some();
        let p = pack("", &all.iter().collect::<Vec<_>>()).unwrap();
        for one in &all {
            let own = code::share(one).unwrap();
            assert!(p.code.contains(&own[code::MARK.len()..]) && !p.code.contains(&own));
            assert_eq!(read(&own), Ok(Parcel::Level(Box::new(one.clone()))));
            // A file is one, too. There has to be some name in that.
            let mut named = one.clone();
            named.name = one.title().into();
            assert_eq!(read(&one.to_text()), Ok(Parcel::Level(Box::new(named))));
        }
        // What the versions before this one do with it: they know no such level.
        assert_eq!(code::read(&p.code), Err(code::NEWER.into()));
        assert_eq!(code::read(&to_file(&p)), Err(code::NEWER.into()));
    }

    #[test]
    fn only_what_is_finished_goes_along() {
        let [a, b, _] = some();
        let mut changed = b.clone();
        changed.set(40, 18, Tile::ROCK);
        let idle = flat("Not Yet", Material::Rock);
        let p = pack("Mixed", &[&idle, &a, &changed]).unwrap();
        assert_eq!((p.levels, p.left.iter().map(|l| l.name.as_str()).collect::<Vec<_>>()), (1, vec!["Not Yet", "Second Teapot"]));
        assert_eq!(opened(&p.code).levels, [a]);
        assert_eq!(pack("Mixed", &[&idle, &changed]), Err(NONE_FINISHED.into()));
        assert_eq!(pack("Mixed", &[]), Err(NONE_FINISHED.into()));
    }

    #[test]
    fn levels_that_are_not_proven_stay_behind_and_the_rest_come_in() {
        let [a, b, _] = some();
        let good = body(&pack("Week", &[&a, &b]).unwrap().code);
        // Levels written by somebody who does not play by our rules.
        let forge = |codes: &[String]| {
            let mut out = good[..1 + COUNT + 4 * BYTE].to_vec();
            number(&mut out, COUNT, codes.len());
            for c in codes {
                number(&mut out, LENGTH, c.len() - code::MARK.len());
                out.extend(c.bytes().skip(code::MARK.len()).filter_map(code::number_of));
            }
            code::spell(code::GROUP, &out)
        };
        let own = |p: &Plan| code::share(p).unwrap();
        assert_eq!(forge(&[own(&a), own(&b)]), pack("Week", &[&a, &b]).unwrap().code);
        // One without a run, one from the future, a group within the group, and a letter that is wrong.
        let idle = code::to_code(&flat("Not Yet", Material::Rock));
        let future = code::spell(60, &[1, 2, 3]);
        let group = pack("", &[&a]).unwrap().code;
        let mut wrong = own(&b);
        wrong.replace_range(20..21, if &wrong[20..21] == "a" { "b" } else { "a" });
        let got = opened(&forge(&[idle.clone(), own(&a), future.clone(), group, wrong, own(&b)]));
        assert_eq!((got.name.as_str(), got.levels), ("Week", vec![a, b]));
        let left: Vec<&str> = got.left.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(left, ["Not Yet", "number 3", "number 4", "number 5"]);
        assert_eq!((got.left[1].why.as_str(), got.left[2].why.as_str()), (code::NEWER, code::NEWER));
        let e = read(&forge(&[idle, future])).unwrap_err();
        assert!(e.contains("Not Yet and number 2"), "{e}");
    }

    #[test]
    fn damaged_codes_are_turned_down_whole() {
        let [a, b, _] = some();
        let code = pack("Week", &[&a, &b]).unwrap().code;
        let places: Vec<usize> = (0..code.len()).collect();
        threads::parallel(&places, threads::spare(), |_, at| {
            // Not even the level that is all there comes out of half a code.
            assert!(read(&code[..*at]).is_err(), "the first {at} letters");
            let other = if code.as_bytes()[*at] == b'x' { 'y' } else { 'x' };
            assert!(read(&format!("{}{other}{}", &code[..*at], &code[at + 1..])).is_err(), "letter {at} changed");
            assert!(read(&format!("{}{}", &code[..*at], &code[at + 1..])).is_err(), "letter {at} gone");
        });
        assert_eq!(read(&code[..code.len() - 9]), Err(DAMAGED.into()));
        // A whole one after a broken one is still found.
        assert_eq!(opened(&format!("{} oh no, again: {code}", &code[..50])).levels.len(), 2);
    }

    /// The checksum is right here, so somebody meant it.
    #[test]
    fn no_group_can_do_any_harm() {
        let [a, ..] = some();
        let good = body(&pack("Week", &[&a]).unwrap().code);
        let name = 1 + COUNT + 4 * BYTE;
        let said = |body: &[u8]| read(&code::spell(code::GROUP, body)).err();
        for n in 0..good.len() {
            assert_eq!(said(&good[..n]).as_deref(), Some(DAMAGED), "{n} letters of it");
        }
        assert_eq!(said(&[&good[..], &[0]].concat()).as_deref(), Some(DAMAGED), "more than there should be");
        let with = |at: usize, new: &[u8]| [&good[..at], new, &good[at + new.len()..]].concat();
        assert_eq!(said(&with(0, &[VERSION + 1])).as_deref(), Some(code::NEWER));
        assert_eq!(said(&with(0, &[0])).as_deref(), Some(DAMAGED));
        assert_eq!(said(&with(1, &[61, 61])).as_deref(), Some(DAMAGED), "a name without end");
        assert_eq!(said(&with(3, &[61, 61])).as_deref(), Some(DAMAGED), "no byte is that big");
        assert_eq!(said(&with(name, &[61, 61])).as_deref(), Some(TOO_BIG), "thousands of levels");
        assert_eq!(said(&with(name, &[0, 0])).as_deref(), Some(DAMAGED), "none at all");
        assert_eq!(said(&with(name + COUNT, &[61; LENGTH])).as_deref(), Some(DAMAGED), "a level longer than the code");
        let start = std::time::Instant::now();
        assert_eq!(said(&vec![1; MOST_LETTERS + 1]).as_deref(), Some(TOO_BIG));
        assert!(start.elapsed().as_secs() < 5);
        // A name that would make a mess of a line of text or of a file.
        let mut rude = vec![VERSION];
        let words = "a\n#../b\u{7}";
        number(&mut rude, COUNT, words.len());
        words.bytes().for_each(|b| number(&mut rude, BYTE, b as usize));
        rude.extend(&good[name..]);
        assert_eq!(opened(&code::spell(code::GROUP, &rude)).name, "a ../b");
    }

    #[test]
    fn there_is_an_end_to_how_many_can_go() {
        let [a, ..] = some();
        let plans = vec![&a; MOST_LEVELS + 1];
        assert!(pack("", &plans).is_err_and(|e| e.contains("100")));
        let start = std::time::Instant::now();
        let p = pack("", &plans[1..]).unwrap();
        let packed = start.elapsed();
        assert_eq!(opened(&p.code).levels.len(), MOST_LEVELS);
        println!("{MOST_LEVELS} levels in {} letters, packed in {packed:?} and opened in {:?}", p.code.len(), start.elapsed() - packed);
    }

    #[test]
    fn long_runs_cannot_keep_the_game_busy() {
        // Nearly an hour of standing about, which is hardly anything as a code.
        let mut slow = flat("Slow", Material::Rock);
        let mut tape = Tape::blank(true);
        (0..850_000).for_each(|_| tape.note(&Controls::default()));
        (0..3000).for_each(|_| tape.note(&Controls { x: 1.0, ..Default::default() }));
        slow.finished_by(&tape).expect("nothing is in the way");
        let two = pack("", &[&slow, &slow]).unwrap();
        assert_eq!(opened(&two.code).levels.len(), 2, "two hours are all right");
        assert!(pack("", &[&slow, &slow, &slow]).is_err_and(|e| e.contains("two hours")));
        // Somebody else may write one all the same.
        let own = code::share(&slow).unwrap();
        let mut body = vec![VERSION];
        number(&mut body, COUNT, 0);
        number(&mut body, COUNT, MOST_LEVELS);
        for _ in 0..MOST_LEVELS {
            number(&mut body, LENGTH, own.len() - code::MARK.len());
            body.extend(own.bytes().skip(code::MARK.len()).filter_map(code::number_of));
        }
        let start = std::time::Instant::now();
        assert_eq!(read(&code::spell(code::GROUP, &body)), Err(TOO_BIG.into()));
        assert!(start.elapsed().as_secs() < 5, "it kept us busy for {:?}", start.elapsed());
    }

    #[test]
    fn names_are_listed_as_people_say_them() {
        let list = |n: usize| listed(["a", "b", "c", "d", "e", "f"][..n].iter().copied());
        assert_eq!([0, 1, 2, 4, 5, 6].map(list), ["", "a", "a and b", "a, b, c and d", "a, b, c and 2 more", "a, b, c and 3 more"]);
        let left = |name: &str, why: &str| Left { name: name.into(), why: why.into() };
        assert_eq!(excuse(&[]), "");
        assert_eq!(excuse(&[left("a", "It is late."), left("b", "It rains."), left("c", "It is late.")]), " Left out: a, b and c. It is late. It rains.");
    }
}
