//! The Mac edition: a small port in the menu bar, and a menu that says what is in use.
//!
//! `--print [path]` writes the same to the terminal, `--open` opens the menu at once. The checks on GitHub use both.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[cfg(target_os = "macos")]
mod look;
#[cfg(target_os = "macos")]
mod menu;
mod reports;

fn main() {
    #[cfg(target_os = "macos")]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|a| a == "--print") {
            let mut sections = look::everything();
            if let Some(path) = args.get(1) {
                sections.insert(0, look::path(path));
            }
            print!("{}", reports::as_text(&sections));
        } else {
            menu::run(args.iter().any(|a| a == "--open"));
        }
    }
    #[cfg(not(target_os = "macos"))]
    eprintln!("This edition only runs on a Mac. The Windows edition is in the folder \"rust\".");
}
