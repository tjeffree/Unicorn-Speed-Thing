//! New versions of the game: whether there is one, and putting it in the place of this one.
//!
//! GitHub is asked once, as the game starts, and is told nothing but which game is asking. If the player wants the new
//! version, its zip is fetched and compared with the checksum GitHub has for it. Windows does not let go of the exe of a
//! game that is running, but does let it have another name. So the old one steps aside, the new one takes its name, and
//! whatever starts the game next starts that. It also throws the old one away.
//!
//! What cannot be done is left to the player, with the page to get it from. Steam brings its own copies up to date, so one
//! of those never asks.

use crate::engine::{web, zip};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Where players get the game themselves.
pub const PAGE: &str = "https://github.com/tjeffree/Unicorn-Speed-Thing/releases/latest";
/// The names that `release/.github/workflows/release.yml` gives things. Games that are out there go by them.
const GAME: &str = "Unicorn Speed Thing.exe";
const LICENCES: &str = "Licences.txt";

fn zip_of(v: Version) -> String {
    format!("Unicorn-Speed-Thing-{v}-windows.zip")
}

/// The most that is read of what GitHub says about a release, and the biggest zip that is fetched.
const MOST_SAID: usize = 1 << 20;
const MOST_ZIP: usize = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The one that is running.
    pub fn this() -> Self {
        Self::read(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a version of three numbers")
    }

    fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|n| n.parse().ok().filter(|_| n.bytes().all(|b| b.is_ascii_digit())));
        let v = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What there is to tell the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum News {
    #[default]
    Nothing,
    /// There is a newer version.
    Out(Version),
    /// It is on its way, and so many percent of it are here.
    Coming(Version, u32),
    /// It is in place, and is what starts next time.
    Here(Version),
    /// It could not be put in place, so the player has to do it.
    Failed(Version),
}

/// What the game has to do when the button about it is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Nothing,
    Restart,
    OpenPage,
}

/// A release, as far as it matters here.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Latest {
    version: Version,
    /// How long its zip is, and the checksum of that. None if there is no such zip to be had.
    zip: Option<(usize, [u8; 32])>,
}

enum Told {
    Latest(Latest),
    Percent(u32),
    Done(Result<(), String>),
}

/// The one that is made by default never asks anybody, which is for tests and for pictures.
#[derive(Default)]
pub struct Updates {
    pub news: News,
    /// The exe to replace, if this copy looks after itself.
    exe: Option<PathBuf>,
    /// Whether it is from Steam.
    steam: bool,
    asked: bool,
    latest: Option<Latest>,
    coming: Option<Receiver<Told>>,
}

impl Updates {
    /// For the copy of the game that is running.
    pub fn of_this_game() -> Self {
        let exe = std::env::current_exe().map_err(|e| log::warn!("where is the game? {e}")).ok();
        let steam = from_steam(std::env::var_os("SteamAppId").as_deref(), exe.as_deref());
        Self { exe: exe.filter(|_| !steam), steam, ..Self::default() }
    }

    /// Whether the player has any say in this.
    pub fn has_setting(&self) -> bool {
        !self.steam
    }

    /// Asks whether there is a newer version, unless that has been asked. The answer comes when it comes.
    pub fn look(&mut self) {
        let Some(exe) = self.exe.clone().filter(|_| !std::mem::replace(&mut self.asked, true)) else { return };
        self.coming = in_the_background(move |tell| {
            tidy_up(&exe);
            match ask() {
                Ok(l) => {
                    log::info!("this is version {}, and the latest is {}", Version::this(), l.version);
                    let _ = tell.send(Told::Latest(l));
                }
                // Nobody needs to know: there are many good reasons not to be on the web.
                Err(e) => log::info!("no news of a newer version: {e}"),
            }
        });
    }

    /// Takes in what has come since the last time.
    pub fn listen(&mut self) {
        while let Some(told) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            self.hear(told, Version::this());
        }
    }

    fn hear(&mut self, told: Told, this: Version) {
        self.news = match (told, self.news) {
            (Told::Latest(l), _) if l.version > this => {
                let v = l.version;
                self.latest = Some(l);
                News::Out(v)
            }
            (Told::Percent(p), News::Coming(v, _)) => News::Coming(v, p),
            (Told::Done(Ok(())), News::Coming(v, _)) => {
                log::info!("version {v} is in place");
                News::Here(v)
            }
            (Told::Done(Err(e)), News::Coming(v, _)) => {
                log::warn!("version {v} could not be put in place: {e}");
                News::Failed(v)
            }
            (_, news) => news,
        };
    }

    /// The button was pressed.
    pub fn press(&mut self) -> Answer {
        match (self.news, &self.latest, &self.exe) {
            (News::Out(v), Some(Latest { zip: Some((long, sum)), .. }), Some(exe)) => {
                let (long, sum, exe) = (*long, *sum, exe.clone());
                self.news = News::Coming(v, 0);
                self.coming = in_the_background(move |tell| {
                    let end = fetch(v, long, sum, &exe, &tell);
                    let _ = tell.send(Told::Done(end));
                });
                if self.coming.is_none() {
                    self.news = News::Failed(v);
                }
                Answer::Nothing
            }
            (News::Out(_) | News::Failed(_), ..) => Answer::OpenPage,
            (News::Here(_), ..) => Answer::Restart,
            (News::Nothing | News::Coming(..), ..) => Answer::Nothing,
        }
    }
}

fn in_the_background(work: impl FnOnce(Sender<Told>) + Send + 'static) -> Option<Receiver<Told>> {
    let (tell, told) = channel();
    let thread = std::thread::Builder::new().name("update".into());
    thread.spawn(move || work(tell)).map_err(|e| log::warn!("no thread for updates: {e}")).ok()?;
    Some(told)
}

/// Steam says so to the games it starts. One of its copies can be started without it, but is still in its folder.
fn from_steam(app: Option<&OsStr>, exe: Option<&Path>) -> bool {
    app.is_some_and(|a| !a.is_empty() && a != "0")
        || exe.is_some_and(|e| e.components().any(|c| c.as_os_str().eq_ignore_ascii_case("steamapps")))
}

fn ask() -> Result<Latest, String> {
    let said = web::get("api.github.com", "/repos/tjeffree/Unicorn-Speed-Thing/releases/latest", MOST_SAID, &mut |_| ())?;
    read(&said)
}

fn read(said: &[u8]) -> Result<Latest, String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        size: usize,
        digest: Option<String>,
    }
    let r: Release = serde_json::from_slice(said).map_err(|e| format!("that is no release: {e}"))?;
    let version = r.tag_name.strip_prefix('v').and_then(Version::read).ok_or(format!("{} is no version", r.tag_name))?;
    let name = zip_of(version);
    let zip = r.assets.iter().find(|a| a.name == name && a.size <= MOST_ZIP);
    let zip = zip.and_then(|a| Some((a.size, checksum(a.digest.as_deref()?)?)));
    Ok(Latest { version, zip })
}

/// From the way GitHub writes it, which is `sha256:` and 64 digits.
fn checksum(text: &str) -> Option<[u8; 32]> {
    let digits = text.strip_prefix("sha256:").filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let mut sum = [0; 32];
    for (i, b) in sum.iter_mut().enumerate() {
        *b = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(sum)
}

fn fetch(v: Version, long: usize, sum: [u8; 32], exe: &Path, tell: &Sender<Told>) -> Result<(), String> {
    let path = format!("/tjeffree/Unicorn-Speed-Thing/releases/download/v{v}/{}", zip_of(v));
    let mut last = 0;
    let zip = web::get("github.com", &path, long, &mut |n| {
        let percent = (n * 100 / long.max(1)) as u32;
        if percent != last {
            last = percent;
            let _ = tell.send(Told::Percent(percent));
        }
    })?;
    if zip.len() != long || Sha256::digest(&zip)[..] != sum {
        return Err("what came is not what was sent".into());
    }
    install(&zip, exe)
}

/// The same name with something after it, in the same folder.
fn beside(exe: &Path, what: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(what);
    name.into()
}

/// The new exe before it is in place, and the old one after that.
const NEW: &str = ".new";
const OLD: &str = ".old";

/// Tries again for a while if it does not work: virus scanners like to hold on to a new exe, and a game that has just been
/// closed to its own.
fn patiently(mut what: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..20 {
        match what() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) => std::thread::sleep(Duration::from_millis(150)),
            end => return end,
        }
    }
    what()
}

fn remove(path: &Path) -> io::Result<()> {
    if path.exists() { patiently(|| fs::remove_file(path)) } else { Ok(()) }
}

/// Throws away what an update has left behind.
fn tidy_up(exe: &Path) {
    for what in [OLD, NEW] {
        if let Err(e) = remove(&beside(exe, what)) {
            log::warn!("{} is still there: {e}", beside(exe, what).display());
        }
    }
}

/// Puts the game from a zip in the place of this one. If that fails, this one is as it was.
fn install(zip: &[u8], exe: &Path) -> Result<(), String> {
    let game = zip::unpack(zip, GAME)?;
    if !game.starts_with(b"MZ") {
        return Err("that is no game".into());
    }
    let (new, old) = (beside(exe, NEW), beside(exe, OLD));
    let end = swap(&game, exe, &new, &old);
    if let Err(e) = end {
        let _ = remove(&new);
        return Err(e.to_string());
    }
    // It goes with the exe, but only if the player has kept them together.
    let licences = exe.with_file_name(LICENCES);
    if licences.exists()
        && let Err(e) = zip::unpack(zip, LICENCES).and_then(|l| fs::write(&licences, l).map_err(|e| e.to_string()))
    {
        log::warn!("{} is still the old one: {e}", licences.display());
    }
    Ok(())
}

fn swap(game: &[u8], exe: &Path, new: &Path, old: &Path) -> io::Result<()> {
    let mut file = File::create(new)?;
    file.write_all(game)?;
    file.sync_all()?;
    drop(file);
    remove(old)?;
    patiently(|| fs::rename(exe, old))?;
    patiently(|| fs::rename(new, exe)).inspect_err(|_| {
        if let Err(e) = patiently(|| fs::rename(old, exe)) {
            log::error!("the game is now called {}: {e}", old.display());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::zip::tests::pack;

    const V: Version = Version(1, 10, 0);

    fn said(tag: &str, assets: &str) -> Vec<u8> {
        format!(r#"{{"url": "x", "tag_name": "{tag}", "draft": false, "assets": [{assets}], "body": "New"}}"#).into_bytes()
    }

    fn asset(name: &str, digest: &str) -> String {
        format!(r#"{{"name": "{name}", "size": 1234, "digest": {digest}, "state": "uploaded"}}"#)
    }

    /// A folder of its own that is gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("unicorn-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn names(&self) -> Vec<String> {
            let mut all: Vec<_> = fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn versions_go_by_their_numbers() {
        let v = |s| Version::read(s);
        assert_eq!(v("1.10.0"), Some(V));
        assert!(v("1.10.0") > v("1.9.12") && v("2.0.0") > v("1.99.99"));
        assert_eq!(V.to_string(), "1.10.0");
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "1.+2.3", "v1.2.3", "1.2.99999999999", " 1.2.3"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert!(Version::this() >= Version(1, 4, 0));
    }

    #[test]
    fn what_github_says_is_read_with_care() {
        let sum = format!("\"sha256:{}\"", "0f".repeat(32));
        let zip = asset("Unicorn-Speed-Thing-1.10.0-windows.zip", &sum);
        let good = Latest { version: V, zip: Some((1234, [15; 32])) };
        assert_eq!(read(&said("v1.10.0", &zip)), Ok(good.clone()));
        assert_eq!(read(&said("v1.10.0", &format!("{}, {zip}", asset("other.zip", "null")))), Ok(good));
        // Then there is a newer one, but the player has to get it.
        for assets in ["".into(), asset("Unicorn-Speed-Thing-1.9.0-windows.zip", &sum), zip.replace("sha256", "md5"), zip.replace("0f0f", "0f"), zip.replace("0f0f", "é0f"), zip.replace(&sum, "null"), zip.replace("1234", "999999999999")] {
            assert_eq!(read(&said("v1.10.0", &assets)), Ok(Latest { version: V, zip: None }), "{assets}");
        }
        for bad in [&b""[..], b"<html>", b"{}", b"[]", &said("nightly", &zip), &said("1.10.0", &zip)] {
            assert!(read(bad).is_err());
        }
    }

    #[test]
    fn copies_from_steam_are_known() {
        let app = |s: &'static str| Some(OsStr::new(s));
        let exe = |s: &'static str| Some(Path::new(s));
        assert!(from_steam(app("480"), None));
        assert!(from_steam(None, exe("D:/SteamLibrary/steamapps/common/Unicorn Speed Thing/Unicorn Speed Thing.exe")));
        assert!(from_steam(None, exe("C:/Steam/SteamApps/common/x.exe")));
        // Steam can start any game somebody likes, and gives those no number.
        assert!(!from_steam(app("0"), exe("C:/Games/x.exe")) && !from_steam(app(""), None));
        assert!(!from_steam(None, exe("C:/Games/steam/x.exe")));
    }

    #[test]
    fn the_new_one_takes_the_place_of_the_old_one() {
        let folder = Folder::new("swap");
        let exe = folder.0.join("My Unicorn.exe");
        fs::write(&exe, "MZ the old one").unwrap();
        let zip = pack(&[("Unicorn Speed Thing/Licences.txt", b"licences"), ("Unicorn Speed Thing/Unicorn Speed Thing.exe", b"MZ the new one")]);
        install(&zip, &exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"MZ the new one");
        assert_eq!(folder.names(), ["My Unicorn.exe", "My Unicorn.exe.old"], "whatever it is called, and nothing else is left lying about");
        // Twice over, with the old one still there, and this time with the licences.
        fs::write(folder.0.join(LICENCES), "old").unwrap();
        install(&zip, &exe).unwrap();
        assert_eq!(fs::read(folder.0.join(LICENCES)).unwrap(), b"licences");
        fs::write(beside(&exe, NEW), "half of o").unwrap();
        tidy_up(&exe);
        assert_eq!(folder.names(), [LICENCES, "My Unicorn.exe"]);
    }

    #[test]
    fn if_it_fails_the_old_one_stays() {
        let folder = Folder::new("fail");
        let exe = folder.0.join(GAME);
        fs::write(&exe, "MZ the old one").unwrap();
        for zip in [b"no zip".to_vec(), pack(&[("readme.txt", b"MZ")]), pack(&[(GAME, b"<html>")])] {
            assert!(install(&zip, &exe).is_err());
        }
        // There is something in the way that cannot be removed.
        fs::create_dir(beside(&exe, NEW)).unwrap();
        assert!(install(&pack(&[(GAME, b"MZ the new one")]), &exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"MZ the old one");
    }

    /// The one thing all of this rests on: an exe that is running can have another name, and another can have its name.
    #[cfg(windows)]
    #[test]
    fn a_running_exe_can_be_replaced() {
        let folder = Folder::new("running");
        let exe = folder.0.join("waits.exe");
        fs::copy(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe"), &exe).unwrap();
        let mut running = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let end = install(&pack(&[(GAME, b"MZ the new one")]), &exe);
        let still = running.try_wait();
        running.kill().unwrap();
        running.wait().unwrap();
        end.unwrap();
        assert!(matches!(still, Ok(None)), "it was running all along");
        assert_eq!(fs::read(&exe).unwrap(), b"MZ the new one");
        tidy_up(&exe);
        assert_eq!(folder.names(), ["waits.exe"]);
    }

    #[test]
    fn the_button_goes_from_one_thing_to_the_next() {
        let mut u = Updates::default();
        u.look();
        assert!(u.coming.is_none(), "nobody is asked in a test");
        assert_eq!(u.press(), Answer::Nothing);
        let latest = |version| Told::Latest(Latest { version, zip: None });
        u.hear(latest(V), V);
        u.hear(latest(V), Version(2, 0, 0));
        assert_eq!(u.news, News::Nothing, "neither this one nor an older one is news");
        u.hear(latest(V), Version(1, 9, 9));
        assert_eq!(u.news, News::Out(V));
        assert_eq!(u.press(), Answer::OpenPage, "there is no zip");
        u.news = News::Coming(V, 0);
        u.hear(Told::Percent(40), V);
        assert_eq!((u.news, u.press()), (News::Coming(V, 40), Answer::Nothing));
        u.hear(Told::Done(Err("no".into())), V);
        assert_eq!((u.news, u.press()), (News::Failed(V), Answer::OpenPage));
        u.news = News::Coming(V, 99);
        u.hear(Told::Done(Ok(())), V);
        assert_eq!((u.news, u.press()), (News::Here(V), Answer::Restart));
    }

    /// The real thing, all but the restart. Run it by hand: it needs the web, and fetches about 15 MB.
    #[test]
    #[ignore = "needs the web"]
    fn the_latest_release_can_be_put_in_place() {
        let folder = Folder::new("real");
        let exe = folder.0.join(GAME);
        fs::write(&exe, "MZ the old one").unwrap();
        let mut u = Updates { exe: Some(exe.clone()), ..Updates::default() };
        let l = ask().unwrap();
        println!("the latest is {l:?}");
        let v = l.version;
        u.hear(Told::Latest(l), Version(0, 0, 1));
        assert_eq!((u.press(), u.news), (Answer::Nothing, News::Coming(v, 0)));
        let mut seen = Vec::new();
        while let News::Coming(_, p) = u.news {
            if seen.last() != Some(&p) {
                seen.push(p);
            }
            std::thread::sleep(Duration::from_millis(2));
            u.listen();
        }
        println!("{seen:?}");
        assert_eq!(u.news, News::Here(v));
        assert!(fs::metadata(&exe).unwrap().len() > 5_000_000);
        assert!(web::get("github.com", "/tjeffree/Unicorn-Speed-Thing/releases/download/v0.0.0/x.zip", 1000, &mut |_| ()).unwrap_err().contains("404"));
        assert!(web::get("github.com", "/", 1000, &mut |_| ()).unwrap_err().contains("more than"));
    }
}
