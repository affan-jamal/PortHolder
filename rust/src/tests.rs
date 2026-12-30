use crate::checks::*;
use crate::ejects::{read_event, watch};
use crate::finish::{is_valid_name, Then};
use crate::lang::{fill, WORDS};
use crate::programs::*;
use crate::{drives, settings};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn ask(question: &str) -> Option<Thing> {
    let running = Running::now();
    understand(question, &running).map(|q| run(&q, &running).unwrap())
}

#[test]
fn reads_powercfg() {
    let found = parse_power_requests(concat!(
        "DISPLAY:\r\n[PROCESS] \\Device\\HarddiskVolume3\\Apps\\chrome.exe\r\nVideo Wake Lock\r\n\r\n",
        "SYSTEM:\r\n[DRIVER] Realtek(R) Audio (HDAUDIO\\FUNC_01)\r\nAn audio stream is currently in use.\r\n\r\n",
        "AWAYMODE:\r\nNone.\r\n\r\nPERFBOOST:\r\n[PROCESS] \\Device\\X\\fast.exe\r\n\r\n"
    ));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], ("\\Device\\HarddiskVolume3\\Apps\\chrome.exe".into(), "Keeps the screen on: Video Wake Lock".into()));
    assert_eq!(found[1].1, "Keeps the PC awake: An audio stream is currently in use");
    assert!(parse_power_requests("DISPLAY:\r\nNone.\r\n\r\nSYSTEM:\r\nNone.\r\n").is_empty());
}

#[test]
fn reads_packages_and_scripts() {
    let slack = r"C:\Program Files\WindowsApps\91750D7E.Slack_4.53.304.0_x64__8she8kybcnzg4\app\Slack.exe";
    assert!(is_from_package(slack, "91750D7E.Slack_8she8kybcnzg4"));
    assert!(is_from_package(r"C:\Windows\SystemApps\Shell.Host_cw5n1h2txyewy\a.exe", "Shell.Host_cw5n1h2txyewy"));
    assert!(!is_from_package(slack, "Other.Slack_8she8kybcnzg4"));
    assert_eq!(describe_script(r#"node "C:\code\my-app\node_modules\.bin\\..\vite\bin\vite.js" --token abc"#), "Runs vite in my-app");
    assert_eq!(describe_script(r"python C:\code\api\server.py"), "Runs server.py in api");
    assert_eq!(describe_script("node server.js"), "Runs server.js");
    assert_eq!(describe_script("postgres.exe --password=x"), "Listening for connections");
}

#[test]
fn lists_only_personal_files() {
    let app = Some(r"D:\App");
    assert!(!is_personal(r"\\?\C:\Windows\Fonts\a.ttf", None));
    assert!(!is_personal(r"\\?\D:\App\data.db", app));
    assert!(is_personal(r"\\?\D:\Photos\a.psd", app));
    assert!(is_personal(r"\\?\D:\Apps\a.psd", app));
}

#[test]
fn refuses_nonsense() {
    for question in ["", "99999", r"C:\no\such\file", "no program is called this"] {
        assert!(ask(question).is_none(), "{question}");
    }
    for question in ["3", ":3", "localhost:3", "http://localhost:3/"] {
        assert_eq!(ask(question).unwrap().title, "Port 3");
    }
}

#[test]
fn ejects_only_external_drives() {
    let system = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
    assert!(drives::device_of(system).is_some());
    assert!(drives::eject(system).is_err());
}

#[test]
fn camera_store_is_readable() {
    let store = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore";
    assert!(settings::children(settings::USER, store).iter().any(|k| k == "webcam"));
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn finds_and_closes_a_real_program() {
    let folder = std::env::current_exe().unwrap().parent().unwrap().join(format!("test-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let (file, ready) = (folder.join("held.txt"), folder.join("port.txt"));
    fs::write(&file, "x").unwrap();
    // A separate program that holds a file and a port until we stop it.
    let script = format!(
        "$f=[IO.File]::Open('{}','Open','ReadWrite','None');$l=New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback,0);$l.Start();[IO.File]::WriteAllText('{}',$l.LocalEndpoint.Port);Start-Sleep 120",
        file.display(),
        ready.display()
    );
    let mut child = Kill(Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]).creation_flags(0x08000000).spawn().unwrap());
    let begun = Instant::now();
    while fs::read_to_string(&ready).map_or(true, |t| t.is_empty()) {
        assert!(begun.elapsed() < Duration::from_secs(20), "the helper program didn't start");
        sleep(Duration::from_millis(50));
    }
    sleep(Duration::from_millis(200));
    let id = child.0.id();
    let found = |thing: &Thing| thing.holders.iter().any(|h| h.target.as_ref().is_some_and(|t| t.pid == id));

    let as_file = ask(&format!("\"{}\"", file.display())).unwrap();
    assert!(found(&as_file), "file");
    let clock = Instant::now();
    let as_folder = ask(folder.to_str().unwrap()).unwrap();
    println!("folder check took {:?}", clock.elapsed());
    assert!(found(&as_folder) && as_folder.holders.iter().any(|h| h.detail == "Has held.txt open"), "folder");
    assert!(as_folder.holders.iter().any(|h| h.more.iter().any(|f| f.name == "File" && f.value == file.to_str().unwrap())), "full path");
    let as_port = ask(&format!("localhost:{}", fs::read_to_string(&ready).unwrap())).unwrap();
    assert!(found(&as_port), "port");
    let holder = &as_port.holders[0];
    assert!(as_port.title.ends_with(&holder.more[0].numbers[0]) && holder.more[0].value.contains("Only this PC"), "who can reach it");
    assert!(holder.blocked.is_none() && !holder.has_window);

    let target = holder.target.clone().unwrap();
    let turned = run(&Query::Uses(target.clone()), &Running::now()).unwrap();
    assert!(turned.holders.iter().any(|h| h.name == "held.txt") && turned.holders.iter().any(|h| h.name == as_port.title), "turned around");
    assert!(turned.holders.iter().all(|h| h.target.is_none()), "only the program itself can be closed");

    let other = Program { started: target.started + 1, ..target.clone() };
    force_close(&other).unwrap();
    sleep(Duration::from_millis(300));
    assert!(child.0.try_wait().unwrap().is_none(), "a reused process id is left alone");
    force_close(&target).unwrap();
    child.0.wait().unwrap();
    assert_ne!(look(id).started, target.started, "one that has ended is not taken for running, even while something holds on to it");
    let running = Running::now();
    for thing in [as_file, as_port] {
        assert!(run(&thing.query, &running).unwrap().holders.is_empty(), "free again");
    }
    assert!(run(&turned.query, &running).unwrap().subject.is_none(), "closed");
    fs::remove_dir_all(&folder).unwrap();
}

/// How fast each part is on this PC: cargo test --release -- --ignored --nocapture
#[test]
#[ignore]
fn speed() {
    fn time<T>(what: &str, job: impl Fn() -> T) {
        let once = || {
            let clock = Instant::now();
            job();
            clock.elapsed()
        };
        println!("{what}: {:?}", (0..10).map(|_| once()).min().unwrap()); // the best of ten, as other programs only ever slow it down
    }
    time("signals", signals);
    time("  sound", crate::sound::players);
    time("glance", glance);
    time("everything", || everything().map_err(|_| ()).unwrap());
    for thing in everything().unwrap() {
        println!("{} {}", thing.title, thing.subtitle);
        for h in thing.holders {
            println!("    {} - {} {}", h.name, h.detail, h.blocked.unwrap_or_default());
        }
    }
    let home = std::env::var("USERPROFILE").unwrap();
    time("a folder search", || ask(&home).unwrap());
}

#[test]
fn moves_and_renames_without_replacing() {
    let root = std::env::current_exe().unwrap().parent().unwrap().join(format!("finish-{}", std::process::id()));
    let (from, folder) = (root.join("a.txt"), root.join("New place"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(&from, "mine").unwrap();
    fs::write(folder.join("a.txt"), "theirs").unwrap();
    let thing = |path: &std::path::Path| ask(path.to_str().unwrap()).unwrap();
    let to = || folder.to_string_lossy().into_owned();

    assert!(Then::Move(to()).run(&thing(&from)).contains("already there"));
    assert_eq!((fs::read_to_string(&from).unwrap(), fs::read_to_string(folder.join("a.txt")).unwrap()), ("mine".into(), "theirs".into()));
    assert_eq!(Then::Rename("b.txt".into()).run(&thing(&from)), "a.txt is now called b.txt.");
    assert_eq!(Then::Rename("B.txt".into()).run(&thing(&root.join("b.txt"))), "b.txt is now called B.txt.");
    assert!(Then::Move(to()).run(&thing(&root.join("B.txt"))).starts_with("B.txt is now in"));
    assert_eq!(fs::read_to_string(folder.join("B.txt")).unwrap(), "mine");
    // A file that is still held stays where it is.
    let held = fs::OpenOptions::new().write(true).share_mode(0).open(folder.join("B.txt"));
    assert!(Then::Rename("c.txt".into()).run(&thing(&folder.join("B.txt"))).contains("couldn't finish"));
    drop(held);
    assert!(!folder.join("c.txt").exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn knows_valid_names() {
    assert!(["a.txt", "Résumé 2", ".gitignore"].into_iter().all(is_valid_name));
    assert!(["", "a.", "a ", "..", "a/b", r"a\b", "a:b", "what?"].into_iter().all(|n| !is_valid_name(n)));
}

#[test]
fn reads_a_refused_eject() {
    let xml = "<Event><EventData><Data Name='ProcessNameLength'>9</Data><Data Name='ProcessId'>4242</Data><Data Name='ProcessName'>\\Device\\HarddiskVolume3\\Tom &amp; Co\\app.exe</Data><Data Name='DeviceInstance'>USB\\X</Data></EventData></Event>";
    assert_eq!(read_event(xml), Some((4242, "\\Device\\HarddiskVolume3\\Tom & Co\\app.exe".into())));
    assert_eq!(read_event("<Event/>"), None);
    assert!(watch(), "Windows accepts the question");
}

#[test]
fn every_text_is_translated() {
    assert_eq!(fill("{1} in {0}", &["{1}", "b"]), "b in {1}");
    let gaps = |text: &str| (0..3).map(|i| text.matches(&format!("{{{i}}}")).count()).collect::<Vec<_>>();
    for row in WORDS {
        assert!(row.iter().all(|text| !text.is_empty() && gaps(text) == gaps(row[0])), "{row:?}");
        assert_eq!(WORDS.iter().filter(|other| other[0] == row[0]).count(), 1, "twice: {}", row[0]);
    }
    // Every t("...") and f("...") in the code, and nothing that is no longer there.
    let mut used = std::collections::HashSet::new();
    for file in fs::read_dir("src").unwrap().map(|f| f.unwrap().path()).filter(|p| !p.ends_with("lang.rs") && !p.ends_with("tests.rs")) {
        let code = fs::read_to_string(&file).unwrap().replace("\\u{201C}", "\u{201C}").replace("\\u{201D}", "\u{201D}").replace("\\u{2026}", "\u{2026}").replace("\\\"", "\u{1}");
        for call in ["t(", "f("] {
            for (at, _) in code.match_indices(call) {
                let before = code[..at].chars().next_back().unwrap();
                let Some(text) = code[at + 2..].trim_start().strip_prefix('"').filter(|_| !before.is_alphanumeric() && !"_.:!".contains(before)) else { continue };
                let text = text[..text.find('"').unwrap()].replace('\u{1}', "\"").replace("\\\\", "\\");
                assert!(WORDS.iter().any(|row| row[0] == text), "{}: {text}", file.display());
                used.insert(text);
            }
        }
    }
    let unused: Vec<_> = WORDS.iter().map(|row| row[0]).filter(|text| !used.contains(*text)).collect();
    assert!(unused.is_empty(), "{unused:?}");
}

/// Windows shows an empty box for an icon it can't find, and refuses a font it doesn't like without a word.
#[test]
fn every_icon_is_in_the_font() {
    use windows_sys::Win32::Graphics::Gdi::*;
    crate::paint::load_icons();
    let mut icons = vec![];
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let source = std::fs::read_to_string(file.unwrap().path()).unwrap();
        icons.extend(source.split("\\u{").skip(1).filter_map(|rest| u32::from_str_radix(rest.split('}').next()?, 16).ok()).filter(|code| (0xE000..0xF900).contains(code)));
    }
    assert!(icons.len() > 40);
    icons.extend(icons.clone().iter().map(|&code| crate::paint::filled(char::from_u32(code).unwrap()) as u32));
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        SelectObject(dc, crate::paint::Fonts::new(1.0).get(crate::paint::Font::Icon));
        for code in icons {
            let mut glyph = 0;
            GetGlyphIndicesW(dc, [code as u16].as_ptr(), 1, &mut glyph, GGI_MARK_NONEXISTING_GLYPHS);
            assert_ne!(glyph, 0xFFFF, "no icon {code:X}");
        }
        DeleteDC(dc);
    }
}

#[test]
fn names_cannot_fool_the_reader() {
    assert_eq!(tidy("Notes\r\n\r\nSafe to close"), "Notes    Safe to close");
    assert_eq!(tidy("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
    assert_eq!(tidy(&"\u{e9}".repeat(500)).chars().count(), 121);
    let named = |path: &str| why_not_close(&Program { pid: 9999, exe: "svchost.exe".into(), path: Some(path.into()), ..Default::default() });
    let windows = std::env::var("SystemRoot").unwrap();
    assert!(named(&format!("{windows}\\System32\\svchost.exe")).is_some());
    assert!(named(r"C:\Users\Public\svchost.exe").is_none());
}

/// Between the question and the answer, a folder on the way becomes a link to another one.
#[test]
fn does_nothing_when_the_place_was_swapped() {
    let root = std::env::current_exe().unwrap().parent().unwrap().join(format!("swap-{}", std::process::id()));
    let (dir, other) = (root.join("dir"), root.join("other"));
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(dir.join("a.txt"), "mine").unwrap();
    fs::write(other.join("a.txt"), "theirs").unwrap();
    let thing = ask(dir.join("a.txt").to_str().unwrap()).unwrap();
    let then = Then::Rename("b.txt".into());
    let places = then.places(&thing);
    assert!(places[0].is_some());
    fs::rename(&dir, root.join("away")).unwrap();
    assert!(Command::new("cmd").args(["/c", "mklink", "/J"]).args([&dir, &other]).creation_flags(0x08000000).output().unwrap().status.success());
    assert!(then.run_there(&thing, &places).contains("couldn't finish"));
    assert_eq!(fs::read_to_string(other.join("a.txt")).unwrap(), "theirs");
    // The same place again, also when the file was saved anew meanwhile.
    fs::remove_dir(&dir).unwrap();
    fs::rename(root.join("away"), &dir).unwrap();
    fs::remove_file(dir.join("a.txt")).unwrap();
    fs::write(dir.join("a.txt"), "saved again").unwrap();
    assert_eq!(then.run_there(&thing, &places), "a.txt is now called b.txt.");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_forged_drop_is_ignored() {
    use crate::main_window::first_dropped;
    let block = |start: u32, wide: u32, text: &[u8]| [&start.to_le_bytes()[..], &[0; 12], &wide.to_le_bytes(), text].concat();
    let path: Vec<u8> = wide(r"C:\Résumé.txt").iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect();
    assert_eq!(first_dropped(&block(20, 1, &path)).as_deref(), Some(r"C:\Résumé.txt"));
    assert_eq!(first_dropped(&block(20, 0, b"C:\\a.txt\0\0")).as_deref(), Some(r"C:\a.txt"));
    for forged in [vec![], vec![0; 4], block(0x7FFFFF00, 1, &path), block(0, 1, &path), block(20, 1, &[]), block(u32::MAX, 0, &path)] {
        assert_eq!(first_dropped(&forged), None);
    }
    assert_eq!(first_dropped(&block(20, 1, &path[..8])).as_deref(), Some(r"C:\R"), "without an end it stops where the block does");
}
