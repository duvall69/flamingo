//! The VODKA launcher starts `flamingo-game.exe` beside it, with its own arguments and variables. This is that program for the game's PC version: it starts
//! `bin\flamingo-engine.exe` (made first, if it is not there: it is the player's own game), passes on what the game says (the launcher's pipes are inherited), and ends when the last of the game's processes has, with its code.
//! (The game begins anew by itself, and has a helper that compiles.) If this program is ended, so is the game.
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, ExitCode};

/// What the launcher asks for.
#[derive(Debug, PartialEq)]
enum Asked {
    /// With the game's own arguments, and the variables that the launcher gives as arguments.
    Play(Vec<String>, Vec<(&'static str, String)>),
    Prepare,
    /// NVIDIA's profile: there is nothing to do.
    Profile,
    Unknown(String),
}

fn asked(args: &[String]) -> Asked {
    match args.first().map(String::as_str) {
        None => Asked::Play(vec!["-skipToIIS".into()], Vec::new()),
        Some("run") => {
            let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
            let of = |flag: &str| args[..end].iter().position(|a| a == flag).and_then(|i| args[..end].get(i + 1)).cloned();
            let variables = [("LARP_CONSOLE", of("--console")), ("LARP_STREAM_BUDGET_MB", of("--stream-budget")), ("LARP_CARD_BUDGET_MB", of("--card-budget"))];
            Asked::Play(args.get(end + 1..).unwrap_or_default().to_vec(), variables.into_iter().filter_map(|(k, v)| Some((k, v?))).collect())
        }
        Some("prepare-shaders") => Asked::Prepare,
        Some("nvprofile") => Asked::Profile,
        Some(other) => Asked::Unknown(other.into()),
    }
}

/// The game's own program, as Windows can start it.
const PROGRAM: &str = "flamingo-engine.exe";

/// The launcher puts what Microsoft, AMD and NVIDIA made beside this program, and the game looks for it beside its own, in `bin`: what is missing there,
/// or is another version, is copied.
fn brought(from: &Path, to: &Path) -> Result<(), String> {
    for name in ["D3D12", "fsr", "dlss", "streamline"] {
        let Ok(files) = std::fs::read_dir(from.join(name)) else { continue };
        for file in files.flatten() {
            let Ok(new) = file.metadata() else { continue };
            let there = to.join(name).join(file.file_name());
            let same = std::fs::metadata(&there).is_ok_and(|old| old.len() == new.len() && old.modified().ok() >= new.modified().ok());
            if !new.is_file() || same {
                continue;
            }
            std::fs::create_dir_all(to.join(name)).and_then(|()| std::fs::copy(file.path(), &there)).map_err(|e| format!("{}: {e}", there.display()))?;
        }
    }
    if to.join("D3D12").join("D3D12Core.dll").is_file() { Ok(()) } else { Err("Direct3D 12 from Microsoft is missing. The launcher gets it: System, Runtimes".into()) }
}

/// On a new PC neither that program nor the pack of its shaders is there yet: both are made here from the player's own copy of the game.
fn made(folder: &Path, program: &Path, game: Option<&Path>) -> Result<(), String> {
    // (`run` says the game's program, `prepare-shaders` its folder.)
    let own = || {
        let given = game.ok_or("which game? Choose its folder in the launcher")?;
        Ok::<_, String>(if given.is_dir() { given.join("game_scarlett_master.exe") } else { given.to_owned() })
    };
    let make = |tool: &str, arguments: &[&std::ffi::OsStr]| {
        let ended = Command::new(folder.join(tool)).args(arguments).current_dir(folder).status().map_err(|e| format!("{tool}: {e}"))?;
        if ended.success() { Ok(()) } else { Err(format!("{tool} could not make what the game needs ({ended})")) }
    };
    if !program.is_file() {
        println!("Making the game's program for this PC, once");
        make("flamingo-tool.exe", &["pc-program".as_ref(), own()?.as_os_str(), program.as_os_str()])?;
    }
    let pack = folder.join("render.pack");
    // (After an update the translator may be another one: what the old one made is made again, from the player's own game as before.)
    let there = pack.is_file();
    let ours = || Command::new(folder.join("flamingo-shaders.exe")).arg("same").arg(&pack).current_dir(folder).status().is_ok_and(|s| s.success());
    if !there || !ours() {
        let why = if there { "This version makes better shaders: making them again" } else { "Making the game's shaders for this PC" };
        println!("{why}, once. This takes a long time");
        let exe = own()?;
        make("flamingo-shaders.exe", &["make".as_ref(), exe.parent().unwrap_or(&exe).as_os_str(), pack.as_os_str()])?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (arguments, variables) = match asked(&args) {
        Asked::Play(arguments, variables) => (arguments, variables),
        Asked::Prepare => (Vec::new(), vec![("LARP_PC_RENDER_COMPILE", "1".to_owned())]),
        Asked::Profile => return ExitCode::from(3),
        Asked::Unknown(what) => {
            eprintln!("error: this version has no '{what}'");
            return ExitCode::from(2);
        }
    };
    let Some(folder) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("bin"))) else { return ExitCode::from(2) };
    let program = folder.join(PROGRAM);
    if let Err(why) = brought(folder.parent().unwrap_or(&folder), &folder) {
        eprintln!("error: {why}");
        return ExitCode::from(2);
    }
    if let Err(why) = made(&folder, &program, args.get(1).map(Path::new)) {
        eprintln!("error: {why}");
        return ExitCode::from(2);
    }
    let mut game = Command::new(program);
    game.args(arguments).current_dir(&folder);
    // (Ours, unless somebody says otherwise. No copies of textures on disk.)
    for (name, value) in [("LARP_PC_FSR", "1"), ("LARP_DSTORAGE_CACHE_GB", "0")] {
        if std::env::var_os(name).is_none() {
            game.env(name, value);
        }
    }
    game.envs(variables);
    match run(game, &folder) {
        // (Windows' codes are whole words, and `ExitCode` has a byte.)
        Ok(code) => std::process::exit(code as i32),
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::from(2)
        }
    }
}

/// Starts it and waits until nothing of it runs any more: the code of the process that ended last.
fn run(mut game: Command, folder: &Path) -> Result<u32, String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::*;
    let failed = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    // SAFETY: plain calls with places of the right sizes. The job is never closed: it ends with this process, and all in it with it.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        // This process is in it too, so that nothing the game starts is ever outside.
        if job.is_null()
            || SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size) == 0
            || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
        {
            return Err(failed("the game's job"));
        }
        let child = game.spawn().map_err(|e| format!("{}: {e}", folder.join(PROGRAM).display()))?;
        window::open(job);
        let mut open: HashMap<u32, HANDLE> = HashMap::new();
        let mut code = 0;
        let mut first = Some(child);
        loop {
            // Everything that runs now, with a handle that keeps its code.
            for id in processes(job) {
                open.entry(id).or_insert_with(|| OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, id));
            }
            // (Of those that end in one look nobody knows the order: one that failed counts.)
            let mut ended = Vec::new();
            open.retain(|_, process| {
                if process.is_null() || WaitForSingleObject(*process, 0) == WAIT_TIMEOUT {
                    return !process.is_null();
                }
                let mut its = 0;
                GetExitCodeProcess(*process, &mut its);
                ended.push(its);
                CloseHandle(*process);
                false
            });
            if let Some(child) = &first {
                if WaitForSingleObject(child.as_raw_handle(), 0) != WAIT_TIMEOUT {
                    let mut its = 0;
                    GetExitCodeProcess(child.as_raw_handle(), &mut its);
                    ended.push(its);
                    first = None;
                }
            }
            code = ended.iter().copied().find(|&its| its != 0).or(ended.first().copied()).unwrap_or(code);
            if first.is_none() && open.is_empty() && processes(job).is_empty() {
                return Ok(code);
            }
            window::look(50);
        }
    }
}

/// The processes of the job, without this one.
fn processes(job: windows_sys::Win32::Foundation::HANDLE) -> Vec<u32> {
    use windows_sys::Win32::System::JobObjects::*;
    #[repr(C)]
    struct List {
        head: [u32; 2],
        ids: [usize; 256],
    }
    let mut list = List { head: [0; 2], ids: [0; 256] };
    // SAFETY: a list as Windows writes it, with its size.
    unsafe { QueryInformationJobObject(job, JobObjectBasicProcessIdList, (&raw mut list).cast(), size_of::<List>() as u32, std::ptr::null_mut()) };
    list.ids[..(list.head[1] as usize).min(256)].iter().map(|&id| id as u32).filter(|&id| id != std::process::id()).collect()
}

/// The launcher ends the game by closing a window of the process it started: this has one, which nobody sees, and passes that on.
mod window {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static JOB: AtomicUsize = AtomicUsize::new(0);

    pub fn open(job: HANDLE) {
        JOB.store(job as usize, Relaxed);
        // (The launcher knows it by this name.)
        let name: Vec<u16> = "larp\0".encode_utf16().collect();
        // SAFETY: a class and a window of this thread's; `name` lives as long as the calls.
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(said), hInstance: GetModuleHandleW(std::ptr::null()), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&class);
            let looks = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let window = CreateWindowExW(looks, name.as_ptr(), name.as_ptr(), WS_POPUP, -32000, -32000, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), class.hInstance, std::ptr::null());
            if window.is_null() {
                eprintln!("warning: the launcher cannot ask the game to close: {}", std::io::Error::last_os_error());
                return;
            }
            SetLayeredWindowAttributes(window, 0, 0, LWA_ALPHA);
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
    }

    /// Waits so long, and hears what is said to the window.
    pub fn look(milliseconds: u32) {
        // SAFETY: this thread's own messages.
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, milliseconds, QS_ALLINPUT);
            let mut message = std::mem::zeroed();
            while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn said(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: as Windows calls it.
        unsafe {
            if message != WM_CLOSE {
                return DefWindowProcW(window, message, w, l);
            }
            let ids = super::processes(JOB.load(Relaxed) as HANDLE);
            EnumWindows(Some(close), (&raw const ids) as LPARAM);
        }
        0
    }

    unsafe extern "system" fn close(window: HWND, ids: LPARAM) -> i32 {
        // SAFETY: the list of `said`, which waits for this.
        unsafe {
            let mut owner = 0;
            GetWindowThreadProcessId(window, &mut owner);
            if (*(ids as *const Vec<u32>)).contains(&owner) && IsWindowVisible(window) != 0 && GetAncestor(window, GA_ROOTOWNER) == window {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_launcher_fetched_comes_to_where_the_game_looks() {
        let root = std::env::temp_dir().join(format!("starter-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(root.join("fsr")).unwrap();
        std::fs::write(root.join("fsr/loader.dll"), "one").unwrap();
        // (Without Microsoft's there is no start, and it says where that is to be had.)
        assert!(brought(&root, &bin).unwrap_err().contains("Runtimes"));
        std::fs::create_dir_all(root.join("D3D12")).unwrap();
        std::fs::write(root.join("D3D12/D3D12Core.dll"), "core").unwrap();
        brought(&root, &bin).unwrap();
        assert_eq!(std::fs::read(bin.join("fsr/loader.dll")).unwrap(), b"one");
        assert_eq!(std::fs::read(bin.join("D3D12/D3D12Core.dll")).unwrap(), b"core");
        // Another version takes the place of the old one.
        std::fs::write(root.join("fsr/loader.dll"), "second").unwrap();
        brought(&root, &bin).unwrap();
        assert_eq!(std::fs::read(bin.join("fsr/loader.dll")).unwrap(), b"second");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_the_launcher_says_is_understood() {
        let of = |text: &str| asked(&text.split(' ').map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(
            of(r"run M:\g\game_scarlett_master.exe --execute --console series-x --stream-budget 900 --card-budget 7168 -- -skipToIIS"),
            Asked::Play(vec!["-skipToIIS".into()], vec![("LARP_CONSOLE", "series-x".into()), ("LARP_STREAM_BUDGET_MB", "900".into()), ("LARP_CARD_BUDGET_MB", "7168".into())])
        );
        assert_eq!(of(r"run M:\g\x.exe --execute --console series-s --"), Asked::Play(vec![], vec![("LARP_CONSOLE", "series-s".into())]));
        assert_eq!(of(r"prepare-shaders M:\g --console series-x --pipelines"), Asked::Prepare);
        assert_eq!((of("nvprofile"), of("translate x")), (Asked::Profile, Asked::Unknown("translate".into())));
    }

    #[test]
    fn the_last_processs_code_is_ours() {
        // (In a process of its own: the job takes this one in, and ends what is left.)
        if std::env::var_os("STARTER_TEST").is_some() {
            let mut shell = Command::new("cmd");
            // The first ends at once, the one it leaves behind later, with a code.
            std::os::windows::process::CommandExt::raw_arg(&mut shell, "/c start /b cmd /c \"ping -n 3 127.0.0.1 >nul & exit 7\" & exit 0");
            std::process::exit(run(shell, Path::new(".")).unwrap() as i32);
        }
        let own = std::env::current_exe().unwrap();
        let began = std::time::Instant::now();
        let ended = Command::new(own).args(["--exact", "tests::the_last_processs_code_is_ours"]).env("STARTER_TEST", "1").status().unwrap();
        assert_eq!(ended.code(), Some(7));
        assert!(began.elapsed().as_secs_f32() > 1.5);
    }
}
