//! The levels people make, one `.lvl` file each, in a folder beside the saves.
//!
//! None of it is ever thrown away: a file that cannot be read is left as it is, and a level that is removed only moves to
//! a folder of its own.
//!
//! Which levels belong together is in a file beside them, [`INDEX`]. The levels know nothing of it, so without that file
//! they are all still there, each by itself.

use super::super::save::Shelf;
use super::code;
use super::parcel::{self, Packed};
use super::plan::{Finish, NAME_LONG, Plan, one_line};
use crate::sim::level::Level;
use crate::sim::tape::Tape;
use crate::threads;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const ENDING: &str = ".lvl";
/// Groups are passed on as text that anybody can open, copy and paste.
const GROUP_ENDING: &str = ".txt";
/// The file that says which levels belong together, and the version of what is in it.
const INDEX: &str = "groups.json";
const INDEX_VERSION: u32 = 1;
/// Letters in a file's name before its ending, with room for a number behind it.
const LONGEST: usize = 40;
const NUMBER: usize = 6;

/// A level somebody made, as it is on the disk.
pub struct Kept {
    /// Its file's name, which stays the same when the level gets another.
    pub file: String,
    pub plan: Plan,
    pub level: Arc<Level>,
    /// How many ticks it was finished in. A plan here has no finish that does not count.
    pub cleared: Option<u32>,
    pub changed: SystemTime,
}

impl Kept {
    fn new(file: String, mut plan: Plan, changed: SystemTime) -> Result<Self, String> {
        plan.tidy();
        let mut level = Arc::new(plan.to_level()?);
        let cleared = plan.cleared(&level);
        if cleared.is_none() && plan.finish.take().is_some() {
            level = Arc::new(plan.to_level()?);
        }
        Ok(Self { file, plan, level, cleared, changed })
    }

    /// The same for a plan whose run has only just been played, by [`Plan::finished_by`] or [`code::proven`]. That takes
    /// longer than all the rest, so it is not done twice.
    fn proven(file: String, mut plan: Plan, changed: SystemTime) -> Result<Self, String> {
        plan.tidy();
        let level = Arc::new(plan.to_level()?);
        if plan.finish.as_ref().is_some_and(|f| f.on != level.id) {
            return Self::new(file, plan, changed);
        }
        let cleared = plan.finish.as_ref().map(Finish::ticks);
        Ok(Self { file, plan, level, cleared, changed })
    }

    fn read(path: &Path) -> Result<Self, String> {
        let file = path.file_name().and_then(|n| n.to_str()).ok_or("its name cannot be read")?;
        let about = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if about.len() > code::LONGEST_FILE as u64 {
            return Err("it is far too big for a level".into());
        }
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::new(file.into(), code::from_file(&text)?, about.modified().unwrap_or(SystemTime::UNIX_EPOCH))
    }
}

/// Levels that somebody has put together. Each is in one group at the most.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    /// Empty if nobody has given it one.
    pub name: String,
    /// The files of its levels, in their order. There may be some among them that this version of the game cannot read.
    pub levels: Vec<String>,
}

/// What there is in every version of [`INDEX`], whatever else is.
#[derive(Deserialize)]
struct AnyIndex {
    version: u32,
}

/// What is in [`INDEX`].
#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    groups: Vec<Group>,
}

pub struct Library {
    folder: Option<PathBuf>,
    /// Newest first.
    pub levels: Vec<Kept>,
    /// Newest first, too.
    pub groups: Vec<Group>,
    /// Whether there is an [`INDEX`] that nothing may be written over: it is from a newer version of the game, or could not be
    /// read just now, or makes no sense and could not be put aside.
    stuck: bool,
}

/// A level's name as a file's: small letters, digits and single hyphens, and nothing that Windows keeps for itself.
fn file_name(name: &str) -> String {
    // "Don't" is dont, not don-t.
    let plain: String = name.chars().filter(|c| !matches!(c, '\'' | '\u{2019}')).map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    let mut name: String = plain.split_whitespace().collect::<Vec<_>>().join("-").chars().take(LONGEST - NUMBER).collect();
    name.truncate(name.trim_end_matches('-').len());
    let port = name.strip_prefix("com").or(name.strip_prefix("lpt")).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if name.is_empty() {
        "level".into()
    } else if port || ["con", "prn", "aux", "nul"].contains(&name.as_str()) {
        format!("level-{name}")
    } else {
        name
    }
}

/// The name with its ending, and with a number if that is taken.
fn free(name: &str, ending: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{name}-{n}{ending}"));
    std::iter::once(format!("{name}{ending}")).chain(numbered).find(|f| !taken(f)).expect("numbers do not run out")
}

/// Written beside and then swapped in, so a crash cannot leave half a file. `what` is for saying that it went wrong.
fn write(path: &Path, text: &str, what: &str) -> Result<(), String> {
    let mut half = path.as_os_str().to_owned();
    half.push(".new");
    std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, path)).map_err(|e| {
        log::warn!("could not save {}: {e}", path.display());
        format!("{what} could not be saved. Is the disk full?")
    })
}

/// The groups as they were last written down, and whether [`INDEX`] is stuck: see [`Library::stuck`]. A file that makes no
/// sense is put aside under another name, and then there are no groups. One that may well make sense, to another version of
/// the game or another time, stays where it is.
fn read_groups(folder: &Path) -> (Vec<Group>, bool) {
    let path = folder.join(INDEX);
    let read = std::fs::metadata(&path).and_then(|about| if about.len() > code::LONGEST_FILE as u64 { Err(std::io::Error::other("it is far too big")) } else { std::fs::read(&path) });
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (Vec::new(), false),
        Err(e) => {
            log::warn!("{} is left alone: {e}", path.display());
            return (Vec::new(), true);
        }
    };
    if serde_json::from_slice::<AnyIndex>(&bytes).is_ok_and(|i| i.version > INDEX_VERSION) {
        log::warn!("{} is left alone: it is from a newer version of the game", path.display());
        return (Vec::new(), true);
    }
    let e = match serde_json::from_slice::<Index>(&bytes) {
        Ok(index) => return (index.groups, false),
        Err(e) => e,
    };
    let aside = free("groups", ".bad.json", |f| folder.join(f).exists());
    log::warn!("{} is put aside as {aside}: {e}", path.display());
    let moved = std::fs::rename(&path, folder.join(aside));
    if let Err(e) = &moved {
        log::warn!("it could not be: {e}");
    }
    (Vec::new(), moved.is_err())
}

impl Library {
    /// Reads them all, and plays every run to see that it still gets to the goal.
    pub fn open(shelf: &Shelf) -> Self {
        let folder = shelf.folder("levels");
        let found = folder.as_ref().and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten().map(|f| f.path());
        let files: Vec<PathBuf> = found.filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lvl"))).collect();
        let read = threads::parallel(&files, threads::spare(), |_, path| {
            Kept::read(path).map_err(|e| log::warn!("{} is left out: {e}", path.display())).ok()
        });
        let mut levels: Vec<Kept> = read.into_iter().flatten().collect();
        levels.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.file.cmp(&b.file)));
        let (mut groups, stuck) = folder.as_deref().map_or((Vec::new(), false), read_groups);
        // Somebody may have been at the levels meanwhile, or at the groups. A level that is there but cannot be read keeps
        // its place, for another version of the game may know what to do with it.
        let mut there: BTreeSet<&str> = files.iter().filter_map(|f| f.file_name()?.to_str()).collect();
        for g in &mut groups {
            g.name = one_line(&g.name, NAME_LONG);
            g.levels.retain(|f| there.remove(f.as_str()));
        }
        groups.retain(|g| !g.levels.is_empty());
        Self { folder, levels, groups, stuck }
    }

    /// Saves a level over a file of the library, or as a new one, and returns the file's name. A run that does not get to
    /// the goal is not kept.
    pub fn keep(&mut self, file: Option<&str>, plan: &Plan) -> Result<String, String> {
        // Only names the library gave out itself are written to, so none can lead out of the folder.
        let old = file.and_then(|f| self.levels.iter().position(|k| k.file == f));
        let file = match old {
            Some(i) => self.levels[i].file.clone(),
            None => self.free_file(plan),
        };
        self.store(Kept::new(file, plan.clone(), SystemTime::now())?, old)
    }

    /// Finishes a level nobody had finished, with a run by whoever is playing.
    pub fn finish(&mut self, file: &str, tape: &Tape) -> Result<(), String> {
        let Some(i) = self.levels.iter().position(|k| k.file == file) else { return Ok(()) };
        let mut plan = self.levels[i].plan.clone();
        if plan.finished_by(tape).is_some() {
            self.store(Kept::proven(file.into(), plan, SystemTime::now())?, Some(i))?;
        }
        Ok(())
    }

    /// Saves the levels of a group that somebody has sent, and returns the file of each or why there is none. Opening the
    /// group has proven them.
    pub fn take_in(&mut self, sent: Vec<Plan>) -> Vec<Result<String, String>> {
        let store = |p: Plan| self.store(Kept::proven(self.free_file(&p), p, SystemTime::now())?, None);
        sent.into_iter().map(store).collect()
    }

    /// Writes a level to its file and puts it first, in place of the one that was there before.
    fn store(&mut self, kept: Kept, old: Option<usize>) -> Result<String, String> {
        if let Some(folder) = &self.folder {
            write(&folder.join(&kept.file), &kept.plan.to_text(), "The level")?;
        }
        if let Some(i) = old {
            self.levels.remove(i);
        }
        let file = kept.file.clone();
        self.levels.insert(0, kept);
        Ok(file)
    }

    /// A name for the file of a new level.
    fn free_file(&self, plan: &Plan) -> String {
        free(&file_name(&plan.name), ENDING, |f| self.taken(f))
    }

    /// Whether there is such a file, be it one that could not be read.
    fn taken(&self, file: &str) -> bool {
        self.levels.iter().any(|k| k.file.eq_ignore_ascii_case(file)) || self.folder.as_ref().is_some_and(|f| f.join(file).exists())
    }

    /// Moves a level to the folder `removed`, where whoever slipped can still find it. Whether it is gone from here, and
    /// from its group.
    pub fn remove(&mut self, file: &str) -> bool {
        let Some(i) = self.levels.iter().position(|k| k.file == file) else { return false };
        if let Some(folder) = &self.folder {
            let away = folder.join("removed");
            let to = away.join(free(file.rsplit_once('.').map_or(file, |(name, _)| name), ENDING, |f| away.join(f).exists()));
            match std::fs::create_dir_all(&away).and_then(|()| std::fs::rename(folder.join(file), to)) {
                // Somebody was here before.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    log::warn!("could not remove {file}: {e}");
                    return false;
                }
                Ok(()) => {}
            }
        }
        self.levels.remove(i);
        if self.group_of(file).is_some() {
            self.pull(file);
            // If that cannot be saved it drops out by itself the next time.
            let _ = self.keep_groups();
        }
        true
    }

    // ------------------------------------------------------------ groups

    fn keep_groups(&self) -> Result<(), String> {
        let Some(folder) = &self.folder else { return Ok(()) };
        if self.stuck {
            return Err(format!("Groups cannot be saved. The file {INDEX} cannot be read, or is from a newer version of the game."));
        }
        let index = Index { version: INDEX_VERSION, groups: self.groups.clone() };
        let text = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
        write(&folder.join(INDEX), &text, "The groups")
    }

    /// Takes a level out of whatever group it is in.
    fn pull(&mut self, file: &str) {
        self.groups.iter_mut().for_each(|g| g.levels.retain(|f| f != file));
    }

    /// The group of every level that is in one, by its file.
    pub fn places(&self) -> BTreeMap<&str, usize> {
        self.groups.iter().enumerate().flat_map(|(i, g)| g.levels.iter().map(move |f| (f.as_str(), i))).collect()
    }

    pub fn group_of(&self, file: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.levels.iter().any(|f| f == file))
    }

    /// The levels of each group in their order, by their places in [`Library::levels`].
    pub fn members_of_all(&self) -> Vec<Vec<usize>> {
        let place: BTreeMap<&str, usize> = self.levels.iter().enumerate().map(|(i, k)| (k.file.as_str(), i)).collect();
        self.groups.iter().map(|g| g.levels.iter().filter_map(|f| place.get(f.as_str()).copied()).collect()).collect()
    }

    /// Those of one.
    pub fn members(&self, group: usize) -> Vec<usize> {
        self.members_of_all().into_iter().nth(group).unwrap_or_default()
    }

    /// What to call a group with these levels in it. If nobody has given it a name, it goes by them.
    pub fn title_with(&self, group: usize, members: &[usize]) -> String {
        if let Some(g) = self.groups.get(group).filter(|g| !g.name.is_empty()) {
            return g.name.clone();
        }
        let name = |i: usize| self.levels[i].plan.title();
        let [first, rest @ ..] = members else { return "A new group".into() };
        let both = |other: usize| Some(format!("{} and {}", name(*first), name(other))).filter(|t| t.chars().count() <= NAME_LONG);
        match *rest {
            [] => name(*first).into(),
            [other] if let Some(both) = both(other) => both,
            _ => format!("{} and {} more", name(*first), rest.len()),
        }
    }

    pub fn title(&self, group: usize) -> String {
        self.title_with(group, &self.members(group))
    }

    /// Puts levels together in a new group, which is then the first. A group may be empty for as long as somebody is
    /// looking at it: see [`Library::drop_empty`].
    pub fn group(&mut self, name: &str, files: &[String]) -> Result<(), String> {
        files.iter().for_each(|f| self.pull(f));
        let levels = files.iter().filter(|f| self.find(f).is_some()).cloned().collect();
        self.groups.insert(0, Group { name: one_line(name, NAME_LONG), levels });
        self.keep_groups()
    }

    /// Puts a level at the end of a group, or in none. It leaves the one it was in.
    pub fn put(&mut self, file: &str, group: Option<usize>) -> Result<(), String> {
        if self.find(file).is_none() {
            return Ok(());
        }
        self.pull(file);
        if let Some(g) = group.and_then(|g| self.groups.get_mut(g)) {
            g.levels.push(file.into());
        }
        self.keep_groups()
    }

    /// Moves a level so many places on in its group, or back. Returns whether there was room to.
    pub fn shift(&mut self, file: &str, by: i32) -> Result<bool, String> {
        let Some(group) = self.group_of(file) else { return Ok(false) };
        // Those that cannot be read are not seen either, so they do not count as places.
        let all = &self.groups[group].levels;
        let seen: Vec<usize> = (0..all.len()).filter(|i| self.find(&all[*i]).is_some()).collect();
        let Some(from) = seen.iter().position(|i| all[*i] == file) else { return Ok(false) };
        let Some(&to) = from.checked_add_signed(by as isize).and_then(|to| seen.get(to)) else { return Ok(false) };
        let all = &mut self.groups[group].levels;
        let level = all.remove(seen[from]);
        all.insert(to, level);
        self.keep_groups().map(|()| true)
    }

    /// No name at all will do as well.
    pub fn rename(&mut self, group: usize, name: &str) -> Result<(), String> {
        if let Some(g) = self.groups.get_mut(group) {
            g.name = one_line(name, NAME_LONG);
        }
        self.keep_groups()
    }

    /// Takes a group apart. Its levels are each by themselves again.
    pub fn take_apart(&mut self, group: usize) -> Result<(), String> {
        if group < self.groups.len() {
            self.groups.remove(group);
        }
        self.keep_groups()
    }

    /// Forgets the groups with nothing in them.
    pub fn drop_empty(&mut self) {
        let n = self.groups.len();
        self.groups.retain(|g| !g.levels.is_empty());
        if self.groups.len() < n {
            // If that cannot be saved, they are not read back either.
            let _ = self.keep_groups();
        }
    }

    /// The group as a code, with every level in it that is finished.
    pub fn pack(&self, group: usize) -> Result<Packed, String> {
        let plans: Vec<&Plan> = self.members(group).into_iter().map(|i| &self.levels[i].plan).collect();
        parcel::pack(self.groups.get(group).map_or("", |g| &g.name), &plans)
    }

    /// Writes the code of a group to a file, beside the levels that are to be sent.
    pub fn export_group(&self, group: usize, packed: &Packed) -> Result<PathBuf, String> {
        self.send(&self.title(group), GROUP_ENDING, &parcel::to_file(packed), "The file")
    }

    pub fn find(&self, file: &str) -> Option<&Kept> {
        self.levels.iter().find(|k| k.file == file)
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Where levels to send as files are, if there are any yet.
    pub fn shared(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|f| f.join("shared")).filter(|f| f.is_dir())
    }

    /// Writes a level to the folder `shared`, to be sent as a file, and says where it is. Like a code, there is one only of
    /// a level that is finished.
    pub fn export(&self, plan: &Plan) -> Result<PathBuf, String> {
        plan.may_be_shared()?;
        self.send(&plan.name, ENDING, &plan.to_text(), "The level")
    }

    /// Writes a file to the folder `shared`.
    fn send(&self, name: &str, ending: &str, text: &str, what: &str) -> Result<PathBuf, String> {
        let folder = self.folder.as_ref().ok_or("There is no folder to put it in.")?.join("shared");
        std::fs::create_dir_all(&folder).map_err(|e| {
            log::warn!("could not make {}: {e}", folder.display());
            "The folder for it could not be made."
        })?;
        // The same thing twice is one file.
        let other = |f: &str| folder.join(f).exists() && std::fs::read_to_string(folder.join(f)).ok().as_deref() != Some(text);
        let path = folder.join(free(&file_name(name), ending, other));
        write(&path, text, what)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::build::plan::Tile;
    use crate::sim::Controls;
    use crate::sim::level::Material;
    use crate::sim::tape::Tape;

    /// A folder for one test, which is gone after it even if the test fails.
    struct Room(PathBuf);

    impl Room {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("unicorn-library-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn open(&self) -> Library {
            Library::open(&Shelf::at(self.0.clone()))
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn named(name: &str) -> Plan {
        let mut p = Plan::fresh();
        p.name = name.into();
        p
    }

    /// Flat ground, and somebody running along it.
    fn cleared(name: &str) -> Plan {
        let mut p = named(name);
        p.fill((0, 19, 80, 5), Tile::flat(Material::Rock));
        let mut tape = Tape::blank(true);
        (0..3000).for_each(|_| tape.note(&Controls { x: 1.0, ..Default::default() }));
        p.finished_by(&tape).expect("nothing is in the way");
        p
    }

    #[test]
    fn levels_come_back_newest_first_and_keep_their_file() {
        let room = Room::new("back");
        let mut l = room.open();
        assert!(l.levels.is_empty() && l.folder().is_some_and(|f| f.ends_with("levels")));
        let a = l.keep(None, &named("Bean's Big Day!")).unwrap();
        let b = l.keep(None, &cleared("Straight On")).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("beans-big-day.lvl", "straight-on.lvl"));
        assert_eq!(l.levels[0].file, b);
        // The clock on the disk may be coarse.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut p = l.find(&a).unwrap().plan.clone();
        p.name = "Another Day".into();
        assert_eq!(l.keep(Some(&a), &p), Ok(a.clone()));
        let ticks = l.find(&b).unwrap().cleared.expect("nothing is in the way");
        let again = room.open();
        for l in [&l, &again] {
            assert_eq!(l.levels.iter().map(|k| k.file.as_str()).collect::<Vec<_>>(), [a.as_str(), &b]);
            assert_eq!(l.levels[0].plan, p);
            assert_eq!((l.levels[1].cleared, l.levels[1].plan.finish.is_some()), (Some(ticks), true));
            assert_eq!(l.levels[1].level.id, l.levels[1].plan.id());
        }
        let left: Vec<_> = std::fs::read_dir(room.0.join("levels")).unwrap().map(|f| f.unwrap().file_name()).collect();
        assert_eq!(left.len(), 2, "nothing half written is left: {left:?}");
    }

    #[test]
    fn file_names_are_plain_and_never_lead_out() {
        for (name, file) in [
            ("", "level"),
            ("  ", "level"),
            ("../../oh no", "oh-no"),
            ("C:\\Windows\\x", "c-windows-x"),
            ("CON", "level-con"),
            ("Com1", "level-com1"),
            ("com10", "com10"),
            ("lpt\u{b9}", "lpt"),
            ("Don\u{2019}t -- look...down", "dont-look-down"),
            ("\u{1f984}\u{1f984}", "level"),
            ("Caf\u{e9} 24", "caf-24"),
        ] {
            assert_eq!(file_name(name), file, "{name}");
        }
        let long = file_name(&"ab ".repeat(40));
        assert!(long.len() <= LONGEST - NUMBER && !long.ends_with('-'));
        let room = Room::new("names");
        let mut l = room.open();
        assert_eq!(l.keep(Some("../out.lvl"), &named("Same")).unwrap(), "same.lvl");
        assert_eq!(l.keep(None, &named("Same")).unwrap(), "same-2.lvl");
        assert_eq!(l.keep(None, &named("sAME!")).unwrap(), "same-3.lvl");
        assert!(!l.remove("../out.lvl") && !room.0.join("out.lvl").exists());
    }

    #[test]
    fn what_cannot_be_read_is_left_alone() {
        let room = Room::new("broken");
        let folder = room.0.join("levels");
        std::fs::create_dir_all(&folder).unwrap();
        for (file, text) in [("bad.lvl", "this is a poem"), ("huge.lvl", "size 4096 4096\nspawn 5 5\ngoal 9 9"), ("notes.txt", "size 30 17")] {
            std::fs::write(folder.join(file), text).unwrap();
        }
        std::fs::write(folder.join("odd.lvl"), [0xff, 0xfe, 0]).unwrap();
        let mut l = room.open();
        assert!(l.levels.is_empty());
        assert_eq!(l.keep(None, &named("Bad")).unwrap(), "bad-2.lvl");
        assert_eq!(std::fs::read_to_string(folder.join("bad.lvl")).unwrap(), "this is a poem");
    }

    #[test]
    fn removed_levels_can_be_put_back() {
        let room = Room::new("removed");
        let mut l = room.open();
        for _ in 0..2 {
            let file = l.keep(None, &named("Oops")).unwrap();
            assert!(l.remove(&file) && !l.remove(&file) && l.find(&file).is_none());
        }
        assert!(room.open().levels.is_empty());
        let removed = room.0.join("levels/removed");
        assert!(removed.join("oops.lvl").exists() && removed.join("oops-2.lvl").exists());
        std::fs::rename(removed.join("oops.lvl"), room.0.join("levels/oops.lvl")).unwrap();
        assert_eq!(room.open().levels[0].plan, named("Oops"));
    }

    #[test]
    fn a_run_that_no_longer_gets_there_is_dropped() {
        let room = Room::new("runs");
        let mut l = room.open();
        let mut p = cleared("Blocked");
        let file = l.keep(None, &p).unwrap();
        assert!(l.levels[0].cleared.is_some());
        p.set(40, 18, Tile::flat(Material::Rock));
        l.keep(Some(&file), &p).unwrap();
        let k = l.find(&file).unwrap();
        assert!(k.cleared.is_none() && k.plan.finish.is_none() && k.level.fast.is_empty());
        // The same for a file that somebody has been at.
        std::fs::write(room.0.join("levels/edited.lvl"), p.to_text()).unwrap();
        assert!(room.open().levels.iter().all(|k| k.cleared.is_none() && k.plan.finish.is_none()));
    }

    #[test]
    fn it_works_without_a_folder() {
        let mut l = Library::open(&Shelf::nowhere());
        let file = l.keep(None, &cleared("Nowhere")).unwrap();
        assert_eq!(l.keep(None, &named("Nowhere")).unwrap(), "nowhere-2.lvl");
        assert!(l.folder().is_none() && l.export(&named("Nowhere")).is_err());
        assert!(l.find(&file).unwrap().cleared.is_some() && l.remove(&file) && l.levels.len() == 1);
    }

    #[test]
    fn levels_to_send_go_to_a_folder_of_their_own() {
        let room = Room::new("shared");
        let l = room.open();
        let p = cleared("For You");
        let path = l.export(&p).unwrap();
        assert!(path.ends_with("levels/shared/for-you.lvl"));
        assert_eq!(Plan::from_text(&std::fs::read_to_string(&path).unwrap()).unwrap(), p);
        assert_eq!(l.export(&p).unwrap(), path, "the same level again");
        assert!(l.export(&named("For You")).is_err(), "nobody has finished that one");
        let mut other = cleared("For You");
        other.by = "Bean".into();
        assert!(l.export(&other).unwrap().ends_with("for-you-2.lvl"));
        assert!(room.open().levels.is_empty(), "those are copies");
    }

    fn files(l: &Library, group: usize) -> Vec<&str> {
        l.groups[group].levels.iter().map(String::as_str).collect()
    }

    /// Five levels in a folder, from a to e, with b and c in a group.
    fn grouped(room: &Room) -> Library {
        let mut l = room.open();
        for name in ["a", "b", "c", "d", "e"] {
            l.keep(None, &named(name)).unwrap();
        }
        l.group("", &["b.lvl".into(), "c.lvl".into()]).unwrap();
        l
    }

    #[test]
    fn groups_are_there_another_day() {
        let room = Room::new("groups");
        let mut l = grouped(&room);
        assert_eq!(room.open().groups, l.groups);
        assert_eq!((files(&l, 0), l.title(0).as_str(), l.groups[0].name.as_str()), (vec!["b.lvl", "c.lvl"], "b and c", ""));
        // At the end, and out of the one it was in.
        l.put("e.lvl", Some(0)).unwrap();
        l.put("a.lvl", Some(0)).unwrap();
        assert_eq!((files(&l, 0), l.title(0).as_str()), (vec!["b.lvl", "c.lvl", "e.lvl", "a.lvl"], "b and 3 more"));
        l.group("  The\tothers # ", &["c.lvl".into(), "nobody.lvl".into()]).unwrap();
        assert_eq!((files(&l, 0), files(&l, 1), l.title(0).as_str()), (vec!["c.lvl"], vec!["b.lvl", "e.lvl", "a.lvl"], "The others"));
        assert_eq!((l.group_of("c.lvl"), l.group_of("a.lvl"), l.group_of("d.lvl")), (Some(0), Some(1), None));
        l.rename(1, "Mine").unwrap();
        l.rename(0, "").unwrap();
        assert_eq!((l.title(0).as_str(), l.title(1).as_str()), ("c", "Mine"));
        // The order.
        assert_eq!([l.shift("a.lvl", 1), l.shift("a.lvl", -1), l.shift("b.lvl", -1), l.shift("d.lvl", 1)], [Ok(false), Ok(true), Ok(false), Ok(false)]);
        assert_eq!(files(&l, 1), ["b.lvl", "a.lvl", "e.lvl"]);
        assert_eq!(l.shift("b.lvl", 1), Ok(true));
        assert_eq!(files(&l, 1), ["a.lvl", "b.lvl", "e.lvl"]);
        assert_eq!(l.members(1).into_iter().map(|i| l.levels[i].file.as_str()).collect::<Vec<_>>(), files(&l, 1));
        assert_eq!(room.open().groups, l.groups);
        // Nothing is ever deleted by any of this.
        l.put("a.lvl", None).unwrap();
        l.take_apart(1).unwrap();
        assert_eq!((l.groups.len(), l.levels.len(), room.open().levels.len()), (1, 5, 5));
        assert_eq!(room.open().groups, l.groups);
        let left = std::fs::read_dir(room.0.join("levels")).unwrap().count();
        assert_eq!(left, 6, "the levels, the groups and nothing half written");
    }

    #[test]
    fn a_level_stays_in_its_group_whatever_becomes_of_it() {
        let room = Room::new("stays");
        let mut l = grouped(&room);
        let mut p = l.find("b.lvl").unwrap().plan.clone();
        p.name = "Another Name".into();
        p.set(40, 10, Tile::flat(Material::Wood));
        l.keep(Some("b.lvl"), &p).unwrap();
        assert_eq!((files(&l, 0), l.title(0).as_str()), (vec!["b.lvl", "c.lvl"], "Another Name and c"));
        // Unless it is thrown away.
        assert!(l.remove("b.lvl"));
        assert_eq!((files(&l, 0), files(&room.open(), 0)), (vec!["c.lvl"], vec!["c.lvl"]));
        // Another by that name is another level.
        l.keep(None, &named("b")).unwrap();
        assert_eq!(l.group_of("b.lvl"), None);
        assert!(l.remove("c.lvl") && l.groups.len() == 1 && room.open().groups.is_empty());
        l.drop_empty();
        assert!(l.groups.is_empty());
    }

    #[test]
    fn levels_that_are_gone_drop_out_and_those_that_cannot_be_read_do_not() {
        let room = Room::new("gone");
        let mut l = grouped(&room);
        l.put("d.lvl", Some(0)).unwrap();
        l.put("e.lvl", Some(0)).unwrap();
        let folder = room.0.join("levels");
        std::fs::remove_file(folder.join("b.lvl")).unwrap();
        let good = std::fs::read(folder.join("d.lvl")).unwrap();
        std::fs::write(folder.join("d.lvl"), "rules 9999\nsize 30 17").unwrap();
        let mut l = room.open();
        assert_eq!((files(&l, 0), l.members(0).len(), l.title(0).as_str()), (vec!["c.lvl", "d.lvl", "e.lvl"], 2, "c and e"));
        // It is passed over, and still there when it can be read again.
        assert_eq!(l.shift("e.lvl", -1), Ok(true));
        std::fs::write(folder.join("d.lvl"), good).unwrap();
        assert_eq!((files(&room.open(), 0), room.open().members(0).len()), (vec!["e.lvl", "c.lvl", "d.lvl"], 3));
    }

    #[test]
    fn a_broken_list_of_groups_costs_nobody_anything() {
        let room = Room::new("index");
        let l = grouped(&room);
        let folder = room.0.join("levels");
        let good = std::fs::read_to_string(folder.join(INDEX)).unwrap();
        let broken = [good[..good.len() / 2].to_string(), String::new(), "[]".into(), "{\"version\": 1, \"groups\": 7}".into()];
        for (i, text) in broken.iter().enumerate() {
            std::fs::write(folder.join(INDEX), text).unwrap();
            let mut l = room.open();
            assert!(l.levels.len() == 5 && l.groups.is_empty(), "{text}");
            l.group("New", &["a.lvl".into()]).unwrap();
            assert_eq!(room.open().groups.len(), 1);
            let aside = if i == 0 { "groups.bad.json".into() } else { format!("groups-{}.bad.json", i + 1) };
            assert_eq!(&std::fs::read_to_string(folder.join(aside)).unwrap(), text, "what was there is kept");
        }
        // Whatever somebody writes in it: no level twice, none from elsewhere, and names that fit on a line.
        let odd = r#"{"version": 1, "more": 5, "groups": [{"name": "a\nb", "levels": ["b.lvl", "b.lvl", "../levels/c.lvl", "", "groups.json"]}, {"levels": ["b.lvl"]}, {"levels": ["c.lvl"]}, {}]}"#;
        std::fs::write(folder.join(INDEX), odd).unwrap();
        let odd = room.open();
        assert_eq!(odd.groups, [Group { name: "a b".into(), levels: vec!["b.lvl".into()] }, Group { name: String::new(), levels: vec!["c.lvl".into()] }]);
        // From a newer version of the game, which will want it back just as it was, whatever that has made of it.
        for newer in [good.replace("\"version\": 1", "\"version\": 2"), r#"{"version": 7, "groups": {"a": 1}, "colours": []}"#.into()] {
            std::fs::write(folder.join(INDEX), &newer).unwrap();
            let before = std::fs::read_dir(&folder).unwrap().count();
            let mut l = room.open();
            assert!(l.levels.len() == 5 && l.groups.is_empty());
            assert!(l.group("New", &["a.lvl".into()]).is_err_and(|e| e.contains("newer")));
            assert_eq!((std::fs::read_to_string(folder.join(INDEX)).unwrap(), std::fs::read_dir(&folder).unwrap().count()), (newer, before));
        }
        // And one that cannot be read at all just now: here it is a folder.
        std::fs::remove_file(folder.join(INDEX)).unwrap();
        std::fs::create_dir(folder.join(INDEX)).unwrap();
        assert!(room.open().group("New", &["a.lvl".into()]).is_err() && folder.join(INDEX).is_dir());
        std::fs::remove_dir(folder.join(INDEX)).unwrap();
        // No file at all.
        std::fs::write(folder.join(INDEX), "").unwrap();
        std::fs::remove_file(folder.join(INDEX)).unwrap();
        assert!(room.open().levels.len() == l.levels.len() && room.open().groups.is_empty());
        // One that can be neither read nor moved is not written over.
        let mut l = Library { stuck: true, ..room.open() };
        assert!(l.group("", &["a.lvl".into()]).is_err() && !folder.join(INDEX).exists());
        assert_eq!(l.groups.len(), 1, "it is there for now");
    }

    #[test]
    fn a_group_is_sent_as_a_file_of_text() {
        let room = Room::new("send");
        let mut l = room.open();
        let all: Vec<Result<String, String>> = l.take_in(vec![cleared("Up"), named("Down"), cleared("Up"), cleared("Round")]);
        let all: Vec<String> = all.into_iter().map(Result::unwrap).collect();
        assert_eq!(all, ["up.lvl", "down.lvl", "up-2.lvl", "round.lvl"]);
        assert_eq!((l.levels[0].file.as_str(), l.levels.iter().filter(|k| k.cleared.is_some()).count()), ("round.lvl", 3));
        l.group("", &all).unwrap();
        l.group("Con", &[]).unwrap();
        let p = l.pack(1).unwrap();
        assert_eq!((p.levels, p.left.len()), (3, 1));
        let path = l.export_group(1, &p).unwrap();
        assert!(path.ends_with("levels/shared/up-and-3-more.txt"), "{}", path.display());
        assert_eq!(l.export_group(1, &p).unwrap(), path, "the same again");
        let Ok(parcel::Parcel::Group(g)) = parcel::read(&std::fs::read_to_string(&path).unwrap()) else { panic!("it is a group") };
        assert_eq!((g.name.as_str(), g.levels.iter().map(|p| p.name.as_str()).collect::<Vec<_>>()), ("", vec!["Up", "Up", "Round"]));
        l.rename(1, "../../Con").unwrap();
        let path = l.export_group(1, &l.pack(1).unwrap()).unwrap();
        assert!(path.ends_with("levels/shared/con.txt") || path.ends_with("levels/shared/level-con.txt"), "{}", path.display());
        assert!(l.pack(0).is_err() && l.pack(7).is_err(), "there is nothing in it");
        assert_eq!(room.open().levels.len(), 4, "those are copies");
    }

    /// Two hundred levels, each with a run that has to be played.
    #[test]
    fn a_big_library_opens_quickly() {
        let room = Room::new("big");
        let folder = room.0.join("levels");
        std::fs::create_dir_all(&folder).unwrap();
        let text = cleared("One of Many").to_text();
        (0..200).for_each(|i| std::fs::write(folder.join(format!("{i}.lvl")), &text).unwrap());
        let start = std::time::Instant::now();
        let l = room.open();
        println!("{} levels in {:?}", l.levels.len(), start.elapsed());
        assert!(l.levels.len() == 200 && l.levels.iter().all(|k| k.cleared.is_some()));
    }
}
