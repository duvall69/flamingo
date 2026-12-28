//! `Flamingo-Update.exe`: brings a Flamingo that is already there to this version. It carries the new programs behind its own end, puts them in place of the
//! old ones and keeps the old ones in a folder beside them. Settings, saves, profiles and prepared shaders are never touched, and nothing is downloaded.
//!
//! `--pack FOLDER OUT` makes that file: this program with the files of `FOLDER` behind it (`BUILDING.md`).
//! `--folder FLAMINGO --quiet` updates that folder without a question.
#![windows_subsystem = "windows"]

mod card;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use card::Card;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The last bytes of a program that carries files; before them the length of the list, before that the list, before that the files.
const MARK: &[u8; 8] = b"FLMGUPD1";
/// What has to be in a folder for it to be a Flamingo.
const KNOWN: [&str; 3] = ["Flamingo.exe", "flamingo-game.exe", "bin/flamingo_engine.dll"];

struct Carried {
    /// Below the Flamingo folder, with `/`.
    name: String,
    bytes: Vec<u8>,
}

/// A name from the list stays below the folder.
fn safe(name: &str) -> bool {
    !name.is_empty() && !name.contains([':', '\\']) && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

fn joined(program: &[u8], files: &[Carried]) -> Vec<u8> {
    let mut out = program.to_vec();
    let mut list = String::new();
    for f in files {
        out.extend_from_slice(&f.bytes);
        list.push_str(&format!("{}\t{}\n", f.bytes.len(), f.name));
    }
    out.extend_from_slice(list.as_bytes());
    out.extend_from_slice(&(list.len() as u64).to_le_bytes());
    out.extend_from_slice(MARK);
    out
}

fn carried(whole: &[u8]) -> Option<Vec<Carried>> {
    let rest = whole.strip_suffix(MARK)?;
    let (rest, len) = rest.split_last_chunk::<8>()?;
    let (rest, list) = rest.split_at_checked(rest.len().checked_sub(usize::try_from(u64::from_le_bytes(*len)).ok()?)?)?;
    let list = std::str::from_utf8(list).ok()?;
    let entries: Vec<(usize, &str)> = list.lines().map(|l| l.split_once('\t').and_then(|(n, name)| Some((n.parse().ok()?, name)))).collect::<Option<_>>()?;
    let total = entries.iter().try_fold(0usize, |sum, (n, _)| sum.checked_add(*n))?;
    let mut at = rest.len().checked_sub(total)?;
    let mut files = Vec::new();
    for (n, name) in entries {
        if !safe(name) {
            return None;
        }
        files.push(Carried { name: name.into(), bytes: rest[at..at + n].to_vec() });
        at += n;
    }
    (!files.is_empty()).then_some(files)
}

fn is_flamingo(folder: &Path) -> bool {
    KNOWN.iter().all(|name| folder.join(name).is_file())
}

/// Beside this program, or one or two folders above it, or in a `Flamingo` folder there.
fn near(program: &Path) -> Option<PathBuf> {
    program.ancestors().skip(1).take(3).flat_map(|f| [f.to_owned(), f.join("Flamingo")]).find(|f| is_flamingo(f))
}

#[derive(Debug, PartialEq)]
enum Done {
    /// So many files are new; the old ones lie in this folder.
    Updated(usize, PathBuf),
    Already,
}

/// Either all files are replaced, or all are as they were.
fn update(folder: &Path, files: &[Carried]) -> Result<Done, String> {
    let wrong = |what: &str, path: &Path, e: &io::Error| format!("{what} {}: {e}", path.display());
    let new: Vec<_> = files.iter().filter(|f| fs::read(folder.join(&f.name)).map_or(true, |old| old != f.bytes)).collect();
    if new.is_empty() {
        return Ok(Done::Already);
    }
    // A program that runs cannot be opened for writing. (Asked of all of them before anything changes.)
    for name in KNOWN.iter().copied().chain(files.iter().map(|f| f.name.as_str())).chain(["bin/flamingo-engine.exe"]) {
        let path = folder.join(name);
        if path.is_file() && fs::OpenOptions::new().write(true).open(&path).is_err() {
            return Err(format!("{} is in use or may not be written to.\n\nClose the game and the launcher, then start this program again.", path.display()));
        }
    }
    let kept = (1..).map(|n| if n == 1 { format!("before-{VERSION}") } else { format!("before-{VERSION}-{n}") }).map(|n| folder.join(n)).find(|p| !p.exists());
    let kept = kept.ok_or("no name is left for the old files")?;
    let fresh = |f: &Carried| folder.join(format!("{}.new", f.name));
    let sweep = || new.iter().for_each(|f| drop(fs::remove_file(fresh(f))));
    for f in &new {
        let to = fresh(f);
        let made = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&to, &f.bytes)).and_then(|()| fs::read(&to));
        match made {
            Ok(there) if there == f.bytes => {}
            Ok(_) => {
                sweep();
                return Err(format!("{} was not written as it should be.", to.display()));
            }
            Err(e) => {
                sweep();
                return Err(wrong("Could not write", &to, &e));
            }
        }
    }
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut failed = None;
    for f in &new {
        let (to, old) = (folder.join(&f.name), kept.join(&f.name));
        let was = to.is_file();
        let step = (|| {
            if was {
                old.parent().map_or(Ok(()), fs::create_dir_all)?;
                fs::rename(&to, &old)?;
                done.push((to.clone(), Some(old.clone())));
            }
            fs::rename(fresh(f), &to)?;
            if !was {
                done.push((to.clone(), None));
            }
            Ok::<_, io::Error>(())
        })();
        if let Err(e) = step {
            failed = Some(wrong("Could not replace", &to, &e));
            break;
        }
    }
    let Some(why) = failed else { return Ok(Done::Updated(new.len(), kept)) };
    let mut lost = Vec::new();
    for (to, old) in done.iter().rev() {
        let _ = fs::remove_file(to);
        if let Some(old) = old
            && fs::rename(old, to).is_err()
        {
            lost.push(old.display().to_string());
        }
    }
    sweep();
    Err(if lost.is_empty() { format!("{why}\n\nNothing was changed.") } else { format!("{why}\n\nPut these back by hand:\n{}", lost.join("\n")) })
}

fn pack(folder: &Path, out: &Path) -> Result<(), String> {
    fn below(at: &Path, name: &str, files: &mut Vec<Carried>) -> io::Result<()> {
        let mut entries = fs::read_dir(at)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for e in entries {
            let name = format!("{name}{}", e.file_name().to_string_lossy());
            if e.file_type()?.is_dir() {
                below(&e.path(), &format!("{name}/"), files)?;
            } else {
                files.push(Carried { name, bytes: fs::read(e.path())? });
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    below(folder, "", &mut files).map_err(|e| e.to_string())?;
    let own = std::env::current_exe().and_then(fs::read).map_err(|e| e.to_string())?;
    if carried(&own).is_some() {
        return Err("this program carries files already".into());
    }
    fs::write(out, joined(&own, &files)).map_err(|e| e.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Shows it and waits; whether the answer was yes (or OK). Where no card can be drawn, Windows' own box says the same.
fn say(card: &Card) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDOK, IDYES, MB_OK, MB_YESNO, MessageBoxW};
    if let Some(answer) = card::show(card) {
        return answer;
    }
    let text = wide(&[card.title, card.path.unwrap_or_default(), card.text].join("\n\n"));
    let title = wide(&format!("Flamingo {VERSION} update"));
    // SAFETY: both end with a nought and live through the call.
    let answer = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), if card.no.is_some() { MB_YESNO } else { MB_OK }) };
    answer == IDYES || answer == IDOK
}

fn chosen() -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW};
    let title = wide("Where is Flamingo? Choose the folder with Flamingo.exe in it.");
    // SAFETY: the structure is plain data; its text and the path's room live through the calls, and the list is given back once.
    unsafe {
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS;
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let there = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
        CoTaskMemFree(list.cast());
        let len = path.iter().position(|c| *c == 0)?;
        there.then(|| PathBuf::from(String::from_utf16_lossy(&path[..len])))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [first, folder, out] = &args[..]
        && first == "--pack"
    {
        return match pack(Path::new(folder), Path::new(out)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        };
    }
    let quiet = args.iter().any(|a| a == "--quiet");
    let given = args.iter().position(|a| a == "--folder").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    card::sharp();
    let tell = |title: &str, path: Option<&Path>, text: &str, wrong: bool| {
        let path = path.map(|p| p.display().to_string());
        if quiet {
            eprintln!("{}", [title, path.as_deref().unwrap_or_default(), text].join("\n"));
        } else {
            say(&Card { title, text, path: path.as_deref(), yes: "OK", no: None, wrong });
        }
    };
    let own = std::env::current_exe().unwrap_or_default();
    let Some(files) = fs::read(&own).ok().and_then(|whole| carried(&whole)) else {
        tell("This file is not whole", None, "Download it again.", true);
        return ExitCode::FAILURE;
    };
    let folder = match given.or_else(|| near(&own)) {
        Some(folder) => folder,
        None if quiet => return ExitCode::FAILURE,
        None => match chosen() {
            Some(folder) => folder,
            None => return ExitCode::FAILURE,
        },
    };
    if !is_flamingo(&folder) {
        tell("There is no Flamingo in this folder", Some(&folder), "This program only updates one that is already there. Choose the folder with Flamingo.exe in it.", true);
        return ExitCode::FAILURE;
    }
    let ask = Card {
        title: "Update the Flamingo in this folder?",
        text: "Settings, saves and prepared shaders stay as they are. The old programs are kept in a folder beside the new ones.",
        path: Some(&folder.display().to_string()),
        yes: "Update",
        no: Some("Cancel"),
        wrong: false,
    };
    if !quiet && !say(&ask) {
        return ExitCode::FAILURE;
    }
    match update(&folder, &files) {
        Ok(Done::Updated(n, kept)) => {
            tell(&format!("Flamingo is now {VERSION}"), Some(&kept), &format!("{n} files are new. The old ones are in the folder above."), false);
            ExitCode::SUCCESS
        }
        Ok(Done::Already) => {
            tell(&format!("This Flamingo already is {VERSION}"), None, "Nothing was changed.", false);
            ExitCode::SUCCESS
        }
        Err(why) => {
            tell("The update did not go through", None, &why, true);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("flamingo-updater-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(at.join("bin")).unwrap();
        for f in KNOWN {
            fs::write(at.join(f), format!("old {f}")).unwrap();
        }
        fs::write(at.join("settings.ini"), "mine").unwrap();
        at
    }

    fn new_files() -> Vec<Carried> {
        [("Flamingo.exe", "new launcher"), ("bin/flamingo_engine.dll", "new engine"), ("licenses/CREDITS.md", "thanks")]
            .map(|(name, text)| Carried { name: name.into(), bytes: text.into() })
            .into()
    }

    #[test]
    fn what_is_packed_comes_out_again() {
        let whole = joined(b"program", &new_files());
        assert!(whole.starts_with(b"program"));
        let out = carried(&whole).unwrap();
        assert_eq!(out.iter().map(|f| (&*f.name, &*f.bytes)).collect::<Vec<_>>(), new_files().iter().map(|f| (&*f.name, &*f.bytes)).collect::<Vec<_>>());
        assert!(carried(b"program").is_none() && carried(&whole[..whole.len() - 1]).is_none());
        for name in ["../x", "a/../x", "C:/x", "a\\x", "/x", ""] {
            assert!(carried(&joined(b"p", &[Carried { name: name.into(), bytes: vec![1] }])).is_none(), "{name}");
        }
    }

    #[test]
    fn only_the_programs_change_and_the_old_ones_are_kept() {
        let at = folder("update");
        let Ok(Done::Updated(3, kept)) = update(&at, &new_files()) else { panic!() };
        let read = |p: PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!((read(at.join("Flamingo.exe")), read(kept.join("Flamingo.exe"))), ("new launcher".into(), "old Flamingo.exe".into()));
        assert_eq!((read(at.join("settings.ini")), read(at.join("flamingo-game.exe"))), ("mine".into(), "old flamingo-game.exe".into()));
        assert!(!at.join("Flamingo.exe.new").exists());
        assert_eq!(update(&at, &new_files()), Ok(Done::Already));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn nothing_changes_while_it_runs() {
        use std::os::windows::fs::OpenOptionsExt;
        let at = folder("runs");
        // (Shared for reading only, as Windows holds a program that runs.)
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(at.join("bin/flamingo_engine.dll")).unwrap();
        assert!(update(&at, &new_files()).unwrap_err().contains("in use"));
        assert_eq!(fs::read_to_string(at.join("Flamingo.exe")).unwrap(), "old Flamingo.exe");
        assert!(!at.join(format!("before-{VERSION}")).exists());
        drop(held);
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn it_finds_the_flamingo_around_it() {
        let at = folder("near");
        assert_eq!(near(&at.join("Flamingo-Update").join("Flamingo-Update.exe")), Some(at.clone()));
        assert!(near(Path::new("C:/nowhere/at/all/x.exe")).is_none());
        fs::remove_dir_all(at).unwrap();
    }
}
