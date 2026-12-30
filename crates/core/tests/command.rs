use std::collections::BTreeSet;

use loopwin_core::action::{Action, Direction};
use loopwin_core::command::{Command, Mistake, change_path, help, list, name_of, parse};

fn read(line: &str) -> Result<Command, Mistake> {
    parse(&line.split_whitespace().collect::<Vec<_>>())
}

#[test]
fn runs_an_action_by_its_name() {
    assert_eq!(read("run left-half"), Ok(Command::Run(Direction::LeftHalf.into())));
    assert_eq!(read("RUN Top-Left-Quarter"), Ok(Command::Run(Direction::TopLeftQuarter.into())));
    assert_eq!(read("run stash-right"), Ok(Command::Run(Direction::StashRight.into())));
}

#[test]
fn goes_through_several_actions() {
    let steps = [Direction::LeftHalf, Direction::LeftThird];
    assert_eq!(read("run left-half left-third"), Ok(Command::Run(Action::cycle(&steps))));
}

#[test]
fn knows_the_other_commands() {
    for (line, command) in [
        ("", Command::Help),
        ("--help", Command::Help),
        ("list", Command::List),
        ("settings", Command::Settings),
        ("pause", Command::Pause),
        ("resume", Command::Resume),
        ("quit", Command::Quit),
    ] {
        assert_eq!(read(line), Ok(command), "{line}");
    }
}

#[test]
fn says_what_is_wrong() {
    assert_eq!(read("run"), Err(Mistake::NothingToRun));
    assert_eq!(read("jump"), Err(Mistake::UnknownCommand("jump".into())));
    let typo = read("run left-haf").unwrap_err();
    assert_eq!(typo, Mistake::UnknownAction("left-haf".into()));
    assert!(typo.to_string().ends_with("Did you mean left-half?"), "{typo}");
    let nothing_like_it = read("run zzzzzzzzzz").unwrap_err().to_string();
    assert!(!nothing_like_it.contains("Did you mean"), "{nothing_like_it}");
}

#[test]
fn every_action_has_its_own_name_in_the_list() {
    let names: Vec<String> = Direction::all().filter_map(name_of).collect();
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
    // All but a custom size and doing nothing
    assert_eq!(names.len(), Direction::all().count() - 2);
    let list = list();
    for name in &names {
        assert!(list.contains(&format!("  {name} ")), "{name}");
        assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{name}");
        assert!(matches!(read(&format!("run {name}")), Ok(Command::Run(_))), "{name}");
    }
}

/// Scripts of people depend on them.
#[test]
fn names_stay_the_same() {
    let names: Vec<String> = Direction::all().filter_map(name_of).collect();
    assert_eq!(names.join(" "), include_str!("commands.txt").split_whitespace().collect::<Vec<_>>().join(" "));
}

#[test]
fn help_fits_in_a_terminal() {
    assert!(help().lines().all(|l| l.chars().count() <= 100));
}

#[test]
fn changes_only_its_own_folder_in_the_path() {
    let folder = r"C:\Programs\LoopWin";
    let path = r"%USERPROFILE%\bin;C:\Tools";
    let with = change_path(path, folder, true).unwrap();
    assert_eq!(with, r"%USERPROFILE%\bin;C:\Tools;C:\Programs\LoopWin");
    assert_eq!(change_path(&with, folder, true), None);
    assert_eq!(change_path(&with, folder, false).as_deref(), Some(path));
    assert_eq!(change_path(path, folder, false), None);
    assert_eq!(change_path("", folder, true).as_deref(), Some(folder));
    assert_eq!(change_path(r"C:\Tools;", folder, true).unwrap(), r"C:\Tools;C:\Programs\LoopWin");
    // As someone else may have written it
    assert_eq!(change_path("\"c:\\programs\\loopwin\\\";D:\\x", folder, false).as_deref(), Some(r"D:\x"));
}
