//! The levels people make, one `.lvl` file each, in a folder beside the saves.
//!
//! None of it is ever thrown away: a file that cannot be read is left as it is, and a level that is removed only moves to
//! a folder of its own.

use super::super::save::Shelf;
use super::code;
use super::plan::Plan;
use crate::sim::level::Level;
use crate::threads;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const ENDING: &str = ".lvl";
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

pub struct Library {
    folder: Option<PathBuf>,
    /// Newest first.
    pub levels: Vec<Kept>,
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
fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{name}-{n}{ENDING}"));
    std::iter::once(format!("{name}{ENDING}")).chain(numbered).find(|f| !taken(f)).expect("numbers do not run out")
}

/// Written beside and then swapped in, so a crash cannot leave half a file.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let half = path.with_extension("lvl.new");
    std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, path)).map_err(|e| {
        log::warn!("could not save {}: {e}", path.display());
        "The level could not be saved. Is the disk full?".into()
    })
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
        Self { folder, levels }
    }

    /// Saves a level over a file of the library, or as a new one, and returns the file's name. A run that does not get to
    /// the goal is not kept.
    pub fn keep(&mut self, file: Option<&str>, plan: &Plan) -> Result<String, String> {
        // Only names the library gave out itself are written to, so none can lead out of the folder.
        let old = file.and_then(|f| self.levels.iter().position(|k| k.file == f));
        let file = match old {
            Some(i) => self.levels[i].file.clone(),
            None => free(&file_name(&plan.name), |f| self.taken(f)),
        };
        let kept = Kept::new(file.clone(), plan.clone(), SystemTime::now())?;
        if let Some(folder) = &self.folder {
            write(&folder.join(&file), &kept.plan.to_text())?;
        }
        if let Some(i) = old {
            self.levels.remove(i);
        }
        self.levels.insert(0, kept);
        Ok(file)
    }

    /// Whether there is such a file, be it one that could not be read.
    fn taken(&self, file: &str) -> bool {
        self.levels.iter().any(|k| k.file.eq_ignore_ascii_case(file)) || self.folder.as_ref().is_some_and(|f| f.join(file).exists())
    }

    /// Moves a level to the folder `removed`, where whoever slipped can still find it. Whether it is gone from here.
    pub fn remove(&mut self, file: &str) -> bool {
        let Some(i) = self.levels.iter().position(|k| k.file == file) else { return false };
        if let Some(folder) = &self.folder {
            let away = folder.join("removed");
            let to = away.join(free(file.rsplit_once('.').map_or(file, |(name, _)| name), |f| away.join(f).exists()));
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
        true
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
        let folder = self.folder.as_ref().ok_or("There is no folder to put it in.")?.join("shared");
        std::fs::create_dir_all(&folder).map_err(|e| {
            log::warn!("could not make {}: {e}", folder.display());
            "The folder for it could not be made."
        })?;
        let text = plan.to_text();
        // The same level twice is one file.
        let other = |f: &str| folder.join(f).exists() && std::fs::read_to_string(folder.join(f)).ok().as_ref() != Some(&text);
        let path = folder.join(free(&file_name(&plan.name), other));
        write(&path, &text)?;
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
