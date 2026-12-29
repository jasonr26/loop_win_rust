//! The mice that people have tried, read from the same list that is shown on GitHub.

const LIST: &str = include_str!("../../../docs/mice.md");

/// The newest list, which can have more than this version knows.
pub const LIST_URL: &str = "https://github.com/jasonr26/loop_win_rust/blob/master/docs/mice.md";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tested {
    /// The maker and the model.
    pub name: &'static str,
    /// Buttons that open the menu, such as "Middle, mode shift".
    pub buttons: &'static str,
}

pub fn tested() -> Vec<Tested> {
    let rows = LIST.lines().filter_map(|line| {
        let (name, buttons) = line.strip_prefix('|')?.strip_suffix('|')?.split_once('|')?;
        Some(Tested { name: name.trim(), buttons: buttons.trim() })
    });
    // The first two are the heading and the line below it
    rows.skip(2).collect()
}

/// Finds a Logitech mouse by the model that it reports, which may start with words such as "Wireless Mouse".
pub fn find(model: &str) -> Option<Tested> {
    let model = model.to_lowercase();
    tested().into_iter().find(|t| {
        t.name.strip_prefix("Logitech ").is_some_and(|name| {
            model.strip_suffix(&name.to_lowercase()).is_some_and(|rest| rest.is_empty() || rest.ends_with(' '))
        })
    })
}
