//! Commands from a terminal, a script or another app, such as `loopwin run left-half`.

use std::fmt;

use crate::action::{Action, Direction, Direction::*, GROUPS};
use crate::text::{t, tf};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// One action, or several to go through, one each time.
    Run(Action),
    Settings,
    Pause,
    Resume,
    Quit,
    /// These two are answered without LoopWin itself.
    List,
    Help,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mistake {
    UnknownCommand(String),
    UnknownAction(String),
    NothingToRun,
}

/// What `run` calls an action. Scripts depend on these names, so they never change.
pub fn name_of(direction: Direction) -> Option<String> {
    Some(match direction {
        Custom | Cycle | NoAction => return None,
        // The names inside the program would be hard to guess
        HorizontalCenterHalf => "center-half-tall".into(),
        VerticalCenterHalf => "center-half-wide".into(),
        HorizontalCenterThird => "center-third-tall".into(),
        VerticalCenterThird => "center-third-wide".into(),
        FourthFourth => "last-fourth".into(),
        LeftScreen => "screen-left".into(),
        RightScreen => "screen-right".into(),
        TopScreen => "screen-above".into(),
        BottomScreen => "screen-below".into(),
        InitialFrame => "original-position".into(),
        d => {
            let mut name = String::new();
            for c in format!("{d:?}").chars() {
                if c.is_uppercase() && !name.is_empty() {
                    name.push('-');
                }
                name.push(c.to_ascii_lowercase());
            }
            name
        }
    })
}

fn directions() -> impl Iterator<Item = (Direction, String)> {
    Direction::all().filter_map(|d| Some((d, name_of(d)?)))
}

fn action(word: &str) -> Result<Direction, Mistake> {
    directions()
        .find(|(_, name)| name.eq_ignore_ascii_case(word))
        .map(|(d, _)| d)
        .ok_or_else(|| Mistake::UnknownAction(word.into()))
}

/// Reads the words after `loopwin`.
pub fn parse<S: AsRef<str>>(words: &[S]) -> Result<Command, Mistake> {
    let mut words = words.iter().map(AsRef::as_ref);
    let first = words.next().unwrap_or("help");
    Ok(match first.to_lowercase().as_str() {
        "run" => {
            let steps: Vec<Direction> = words.map(action).collect::<Result<_, _>>()?;
            match steps.as_slice() {
                [] => return Err(Mistake::NothingToRun),
                [one] => Command::Run((*one).into()),
                many => Command::Run(Action::cycle(many)),
            }
        }
        "list" => Command::List,
        "settings" => Command::Settings,
        "pause" => Command::Pause,
        "resume" => Command::Resume,
        "quit" => Command::Quit,
        "help" | "--help" | "-h" | "/?" => Command::Help,
        _ => return Err(Mistake::UnknownCommand(first.into())),
    })
}

/// Every command with what it does.
pub fn overview() -> Vec<(String, &'static str)> {
    [
        ("run left-half", "command.help.run"),
        ("run left-half left-third", "command.help.run-more"),
        ("list", "command.help.list"),
        ("settings", "command.help.settings"),
        ("pause", "command.help.pause"),
        ("resume", "command.help.resume"),
        ("quit", "command.help.quit"),
    ]
    .map(|(command, text)| (format!("loopwin {command}"), t(text)))
    .into()
}

/// Everything that `run` can do.
pub fn actions() -> Vec<(String, &'static str)> {
    directions().map(|(d, name)| (name, d.label())).collect()
}

/// How to use the commands.
pub fn help() -> String {
    overview().iter().map(|(command, text)| format!("  {command:<34}{text}")).collect::<Vec<_>>().join("\n")
}

/// The actions in groups.
pub fn list() -> String {
    let group = |(name, directions): &(&str, &[Direction])| {
        let lines = directions.iter().filter_map(|&d| Some(format!("  {:<26}{}", name_of(d)?, d.label())));
        format!("{}\n{}", t(&format!("group.{name}")), lines.collect::<Vec<_>>().join("\n"))
    };
    GROUPS.iter().map(group).collect::<Vec<_>>().join("\n\n")
}

/// Changes where Windows looks for programs, which is a list of folders. Returns `None` if nothing has to change.
pub fn change_path(path: &str, folder: &str, add: bool) -> Option<String> {
    if is_on_path(path, folder) == add {
        return None;
    }
    if !add {
        return Some(path.split(';').filter(|e| !is_on_path(e, folder)).collect::<Vec<_>>().join(";"));
    }
    let separator = if path.is_empty() || path.ends_with(';') { "" } else { ";" };
    Some(format!("{path}{separator}{folder}"))
}

pub fn is_on_path(path: &str, folder: &str) -> bool {
    let plain = |f: &str| f.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
    path.split(';').any(|e| plain(e) == plain(folder))
}

/// How many letters have to change to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    row[row.len() - 1]
}

fn similar(word: &str) -> Option<String> {
    let word = word.to_lowercase();
    let (n, name) = directions().map(|(_, name)| (distance(&word, &name), name)).min()?;
    (n <= 3 && n < word.chars().count()).then_some(name)
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Mistake::UnknownCommand(word) => write!(f, "{}\n\n{}", tf("command.unknown", &[("word", word)]), help()),
            Mistake::UnknownAction(word) => {
                write!(f, "{}", tf("command.unknown-action", &[("word", word)]))?;
                similar(word).map_or(Ok(()), |s| write!(f, "\n{}", tf("command.similar", &[("word", &s)])))
            }
            Mistake::NothingToRun => f.write_str(t("command.what-to-run")),
        }
    }
}
