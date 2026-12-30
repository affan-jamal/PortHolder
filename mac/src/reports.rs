//! What the menu shows, and reading what macOS's own tools say. Nothing here needs a Mac, so its tests run anywhere.
use std::collections::BTreeMap;

/// A program, or a drive with the programs that use it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    /// The app, or the program's own file when it has no app. For a drive, where it is.
    pub path: String,
    /// The processes, each with its own file, so a number that macOS gave away again is noticed.
    pub processes: Vec<(i32, String)>,
    /// Short words on the right, such as port numbers.
    pub badge: String,
    pub facts: Vec<String>,
    /// Only for a drive.
    pub users: Option<Vec<Row>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
    /// Said when there are no rows. Without it the whole section is left out.
    pub empty: &'static str,
    /// Turns the icon in the menu bar red.
    pub private: bool,
}

/// Reads `lsof -F pn`: for each process, the names of what it has open.
pub fn open_by_process(text: &str) -> BTreeMap<i32, Vec<String>> {
    let mut all: BTreeMap<i32, Vec<String>> = BTreeMap::new();
    let mut now = None;
    for line in text.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            now = pid.parse().ok();
        } else if let (Some(name), Some(pid)) = (line.strip_prefix('n'), now) {
            let names = all.entry(pid).or_default();
            if !names.iter().any(|n| n == name) {
                names.push(name.into());
            }
        }
    }
    all
}

/// The ports in names such as `*:3000` and `[::1]:5432`, and whether other devices may connect.
pub fn ports(names: &[String]) -> BTreeMap<u16, bool> {
    let mut all = BTreeMap::new();
    for name in names {
        if let Some((address, port)) = name.rsplit_once(':') {
            if let Ok(port) = port.parse() {
                *all.entry(port).or_insert(false) |= !(address.starts_with("127.") || address == "[::1]" || address == "localhost");
            }
        }
    }
    all
}

/// "3000, 5173 +2"
pub fn short_ports(ports: &BTreeMap<u16, bool>) -> String {
    let shown: Vec<String> = ports.keys().take(2).map(u16::to_string).collect();
    let more = if ports.len() > 2 { format!(" +{}", ports.len() - 2) } else { String::new() };
    shown.join(", ") + &more
}

/// Reads `pmset -g assertions`: which processes keep the Mac or its screen awake.
pub fn keeping_awake(text: &str) -> BTreeMap<i32, bool> {
    let mut found: Vec<(i32, bool)> = vec![];
    let mut last_counts = false;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("pid ") {
            let owner = rest.split_once('(').and_then(|(pid, rest)| Some((pid.parse::<i32>().ok()?, rest.split_once("): ")?)));
            let kind = owner.and_then(|(_, (_, rest))| rest.split_once("] ")).and_then(|(_, rest)| rest.split_whitespace().nth(1));
            let screen = matches!(kind, Some("PreventUserIdleDisplaySleep" | "NoDisplaySleepAssertion"));
            let counts = screen || matches!(kind, Some("PreventUserIdleSystemSleep" | "PreventSystemSleep" | "NoIdleSleepAssertion"));
            // powerd only repeats that the screen is on.
            last_counts = counts && owner.is_some_and(|(_, (name, _))| name != "powerd");
            if let (true, Some((pid, _))) = (last_counts, owner) {
                found.push((pid, screen));
            }
        } else if let Some(pid) = line.strip_prefix("Created for PID: ").filter(|_| last_counts) {
            // The sound system does it on behalf of the program that plays.
            if let (Ok(pid), Some(last)) = (pid.trim_end_matches('.').parse(), found.last_mut()) {
                last.0 = pid;
            }
        }
    }
    let mut all = BTreeMap::new();
    for (pid, screen) in found {
        *all.entry(pid).or_insert(false) |= screen;
    }
    all
}

/// The app that a program's file belongs to. Tools that merely lie inside an app, such as Xcode's Python, are not that app.
pub fn app_of(file: &str) -> Option<&str> {
    const PARTS: [&str; 6] = ["MacOS/", "Frameworks/", "XPCServices/", "Helpers/", "PlugIns/", "Library/LoginItems/"];
    file.match_indices(".app/Contents/").find(|(at, dot)| PARTS.iter().any(|p| file[at + dot.len()..].starts_with(p))).map(|(at, _)| &file[..at + 4])
}

/// macOS needs these, or starts them again at once.
pub fn is_part_of_macos(path: &str) -> bool {
    let system = path.starts_with("/System/") && !path.starts_with("/System/Applications/");
    system || path.starts_with("/usr/libexec/") || path.starts_with("/usr/sbin/") || path.starts_with("/sbin/")
}

/// Programs choose their own names, and those end up in our questions. So no line breaks, nothing that turns the reading direction around, and not endless.
pub fn tidy(name: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    name.chars().filter(|&c| !turns(c)).map(|c| if c.is_control() { ' ' } else { c }).take(120).collect()
}

/// One row for each app, and one for each process that has no app.
pub fn rows(processes: Vec<(i32, String)>) -> Vec<Row> {
    let mut all: Vec<Row> = vec![];
    for (pid, file) in processes {
        let app = app_of(&file);
        if let Some(row) = app.and_then(|app| all.iter_mut().find(|r| r.path == app)) {
            row.processes.push((pid, file));
            continue;
        }
        let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
        let name = match app {
            Some(app) => last(app).trim_end_matches(".app").into(),
            // Safari and small web windows leave their sound and camera to a helper that doesn't say whose it is.
            None if last(&file).starts_with("com.apple.WebKit") => "Safari or a web view".into(),
            None => last(&file),
        };
        all.push(Row { name: tidy(&name), path: app.unwrap_or(&file).into(), processes: vec![(pid, file.clone())], ..Default::default() });
    }
    all.sort_by_key(|r| r.name.to_lowercase());
    all
}

/// The same as the menu, for a terminal.
pub fn as_text(sections: &[Section]) -> String {
    fn write(row: &Row, indent: usize, out: &mut String) {
        *out += &format!("{:indent$}{}  {}\n", "", row.name, row.badge);
        for fact in &row.facts {
            *out += &format!("{:indent$}    {fact}\n", "");
        }
        for user in row.users.iter().flatten() {
            write(user, indent + 4, out);
        }
    }
    let mut out = String::new();
    for section in sections.iter().filter(|s| !s.rows.is_empty() || !s.empty.is_empty()) {
        out += &format!("{}\n", section.title);
        if section.rows.is_empty() {
            out += &format!("  {}\n", section.empty);
        }
        section.rows.iter().for_each(|r| write(r, 2, &mut out));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ports() {
        let open = open_by_process("p501\nf12\nn*:3000\nf13\nn*:3000\nf14\nn[::1]:5432\np77\nf3\nn127.0.0.1:9229\n");
        assert_eq!(ports(&open[&501]), BTreeMap::from([(3000, true), (5432, false)]));
        assert_eq!(ports(&open[&77]), BTreeMap::from([(9229, false)]));
        assert_eq!(short_ports(&BTreeMap::from([(1, true), (2, true), (3, true)])), "1, 2 +1");
        assert!(open_by_process("").is_empty());
    }

    #[test]
    fn reads_what_keeps_it_awake() {
        let text = "Assertion status system-wide:
   PreventUserIdleSystemSleep     1
Listed by owning process:
   pid 88(powerd): [0x0001] 01:10:02 PreventUserIdleSystemSleep named: \"Powerd - Prevent sleep while display is on\"
   pid 312(coreaudiod): [0x0002] 00:00:33 PreventUserIdleSystemSleep named: \"com.apple.audio.context.preventuseridlesleep\"
\tCreated for PID: 1234.
   pid 900(caffeinate): [0x0003] 00:00:02 PreventUserIdleDisplaySleep named: \"caffeinate command-line tool\"
\tDetails: caffeinate asserting forever
   pid 120(WindowServer): [0x0004] 00:00:00 UserIsActive named: \"com.apple.iohideventsystem\"
\tCreated for PID: 55.";
        assert_eq!(keeping_awake(text), BTreeMap::from([(900, true), (1234, false)]));
    }

    #[test]
    fn finds_the_app() {
        let code = "/Applications/Visual Studio Code.app";
        assert_eq!(app_of(&format!("{code}/Contents/Frameworks/Code Helper.app/Contents/MacOS/Code Helper")), Some(code));
        // Closing Xcode because a Python script has a port open would be wrong.
        let python = "/Applications/Xcode.app/Contents/Developer/Library/Frameworks/Python3.framework/Resources/Python.app";
        assert_eq!(app_of(&format!("{python}/Contents/MacOS/Python")), Some(python));
        assert_eq!(app_of("/opt/homebrew/bin/node"), None);
    }

    #[test]
    fn names_cannot_fool_the_reader() {
        assert_eq!(rows(vec![(1, "/tmp/a\nSafe to quit \u{202E}gpj".into())])[0].name, "a Safe to quit gpj");
    }

    #[test]
    fn one_row_for_each_app() {
        let chrome = "/Applications/Google Chrome.app/Contents";
        let all =
            rows(vec![(1, "/opt/homebrew/bin/node".into()), (2, format!("{chrome}/MacOS/Google Chrome")), (3, format!("{chrome}/Frameworks/Helper.app/Contents/MacOS/Helper")), (4, "/opt/homebrew/bin/node".into())]);
        let short: Vec<_> = all.iter().map(|r| (r.name.as_str(), r.processes.len())).collect();
        assert_eq!(short, [("Google Chrome", 2), ("node", 1), ("node", 1)]);
    }

    #[test]
    fn leaves_macos_alone() {
        assert!(is_part_of_macos("/System/Library/CoreServices/ControlCenter.app"));
        assert!(is_part_of_macos("/usr/libexec/rapportd"));
        assert!(!is_part_of_macos("/System/Applications/Music.app"));
        assert!(!is_part_of_macos("/usr/bin/caffeinate"));
    }
}
