use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

macro_rules! directions {
    ($($(#[$meta:meta])* $group:literal: [$($name:ident = $label:literal),* $(,)?]),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Direction {
            $($($name,)*)*
            Custom,
            Cycle,
        }

        /// Every action a person can pick, in the order menus show them.
        pub const GROUPS: &[(&str, &[Direction])] = &[$(($group, &[$(Direction::$name),*])),*];

        impl Direction {
            pub fn label(self) -> &'static str {
                match self {
                    $($(Direction::$name => $label,)*)*
                    Direction::Custom => "Custom size",
                    Direction::Cycle => "Cycle",
                }
            }
        }
    };
}

directions! {
    "General": [
        Maximize = "Maximize",
        AlmostMaximize = "Almost maximize",
        MaximizeHeight = "Maximize height",
        MaximizeWidth = "Maximize width",
        FillAvailableSpace = "Fill available space",
        Center = "Center",
        RaisedCenter = "Center, slightly raised",
        Minimize = "Minimize",
        MinimizeOthers = "Minimize other windows",
        Close = "Close",
    ],
    "Halves": [
        LeftHalf = "Left half",
        RightHalf = "Right half",
        TopHalf = "Top half",
        BottomHalf = "Bottom half",
        HorizontalCenterHalf = "Center half, tall",
        VerticalCenterHalf = "Center half, wide",
    ],
    "Quarters": [
        TopLeftQuarter = "Top left quarter",
        TopRightQuarter = "Top right quarter",
        BottomLeftQuarter = "Bottom left quarter",
        BottomRightQuarter = "Bottom right quarter",
    ],
    "Thirds": [
        LeftThird = "Left third",
        HorizontalCenterThird = "Center third, tall",
        RightThird = "Right third",
        LeftTwoThirds = "Left two thirds",
        RightTwoThirds = "Right two thirds",
        TopThird = "Top third",
        VerticalCenterThird = "Center third, wide",
        BottomThird = "Bottom third",
        TopTwoThirds = "Top two thirds",
        BottomTwoThirds = "Bottom two thirds",
    ],
    "Fourths": [
        FirstFourth = "First fourth",
        SecondFourth = "Second fourth",
        ThirdFourth = "Third fourth",
        FourthFourth = "Last fourth",
        LeftThreeFourths = "Left three fourths",
        RightThreeFourths = "Right three fourths",
    ],
    "Screens": [
        NextScreen = "Next screen",
        PreviousScreen = "Previous screen",
        LeftScreen = "Screen to the left",
        RightScreen = "Screen to the right",
        TopScreen = "Screen above",
        BottomScreen = "Screen below",
    ],
    "Size": [
        Larger = "Larger",
        Smaller = "Smaller",
        GrowTop = "Grow upwards",
        GrowBottom = "Grow downwards",
        GrowLeft = "Grow to the left",
        GrowRight = "Grow to the right",
        ShrinkTop = "Shrink from the top",
        ShrinkBottom = "Shrink from the bottom",
        ShrinkLeft = "Shrink from the left",
        ShrinkRight = "Shrink from the right",
    ],
    "Move": [
        MoveUp = "Move up",
        MoveDown = "Move down",
        MoveLeft = "Move left",
        MoveRight = "Move right",
    ],
    "Focus": [
        FocusUp = "Focus window above",
        FocusDown = "Focus window below",
        FocusLeft = "Focus window to the left",
        FocusRight = "Focus window to the right",
    ],
    "Stash": [
        StashLeft = "Stash at the left edge",
        StashRight = "Stash at the right edge",
        StashBottom = "Stash at the bottom edge",
        Unstash = "Bring back from the stash",
        UnstashAll = "Bring back all stashed windows",
    ],
    "Other": [
        Undo = "Undo",
        InitialFrame = "Original position",
        NoAction = "Do nothing",
    ],
}

use Direction::*;

impl Direction {
    pub fn all() -> impl Iterator<Item = Direction> {
        GROUPS.iter().flat_map(|(_, d)| *d).copied().chain([Custom])
    }

    /// Where simple snapping actions land, as fractions of the usable screen area.
    pub fn fractions(self) -> Option<Rect> {
        const T: f64 = 1.0 / 3.0;
        let (x, y, w, h) = match self {
            Maximize => (0.0, 0.0, 1.0, 1.0),
            AlmostMaximize => (0.05, 0.05, 0.9, 0.9),
            TopHalf => (0.0, 0.0, 1.0, 0.5),
            BottomHalf => (0.0, 0.5, 1.0, 0.5),
            LeftHalf => (0.0, 0.0, 0.5, 1.0),
            RightHalf => (0.5, 0.0, 0.5, 1.0),
            HorizontalCenterHalf => (0.25, 0.0, 0.5, 1.0),
            VerticalCenterHalf => (0.0, 0.25, 1.0, 0.5),
            TopLeftQuarter => (0.0, 0.0, 0.5, 0.5),
            TopRightQuarter => (0.5, 0.0, 0.5, 0.5),
            BottomLeftQuarter => (0.0, 0.5, 0.5, 0.5),
            BottomRightQuarter => (0.5, 0.5, 0.5, 0.5),
            LeftThird => (0.0, 0.0, T, 1.0),
            HorizontalCenterThird => (T, 0.0, T, 1.0),
            RightThird => (2.0 * T, 0.0, T, 1.0),
            LeftTwoThirds => (0.0, 0.0, 2.0 * T, 1.0),
            RightTwoThirds => (T, 0.0, 2.0 * T, 1.0),
            TopThird => (0.0, 0.0, 1.0, T),
            VerticalCenterThird => (0.0, T, 1.0, T),
            BottomThird => (0.0, 2.0 * T, 1.0, T),
            TopTwoThirds => (0.0, 0.0, 1.0, 2.0 * T),
            BottomTwoThirds => (0.0, T, 1.0, 2.0 * T),
            FirstFourth => (0.0, 0.0, 0.25, 1.0),
            SecondFourth => (0.25, 0.0, 0.25, 1.0),
            ThirdFourth => (0.5, 0.0, 0.25, 1.0),
            FourthFourth => (0.75, 0.0, 0.25, 1.0),
            LeftThreeFourths => (0.0, 0.0, 0.75, 1.0),
            RightThreeFourths => (0.25, 0.0, 0.75, 1.0),
            _ => return None,
        };
        Some(Rect::new(x, y, w, h))
    }

    pub fn switches_screen(self) -> bool {
        matches!(self, NextScreen | PreviousScreen | LeftScreen | RightScreen | TopScreen | BottomScreen)
    }

    pub fn moves_focus(self) -> bool {
        matches!(self, FocusUp | FocusDown | FocusLeft | FocusRight)
    }

    /// Whether it tucks the window behind a screen edge.
    pub fn stashes(self) -> bool {
        matches!(self, StashLeft | StashRight | StashBottom)
    }

    pub fn is_move(self) -> bool {
        matches!(self, MoveUp | MoveDown | MoveLeft | MoveRight)
    }

    /// Whether it changes the window from where it already is, so repeating it keeps going.
    pub fn is_incremental(self) -> bool {
        self.is_move()
            || matches!(
                self,
                Larger
                    | Smaller
                    | GrowTop
                    | GrowBottom
                    | GrowLeft
                    | GrowRight
                    | ShrinkTop
                    | ShrinkBottom
                    | ShrinkLeft
                    | ShrinkRight
            )
    }

    /// Whether it puts the window somewhere that can be previewed.
    pub fn has_frame(self) -> bool {
        !(matches!(self, NoAction | Minimize | MinimizeOthers | Close | Cycle | UnstashAll)
            || self.switches_screen()
            || self.moves_focus())
    }

    /// Whether the frame depends only on the screen and the window's size, so it can be redone on another screen.
    pub fn is_stateless(self) -> bool {
        self.fractions().is_some() || matches!(self, Custom | Center | RaisedCenter)
    }

    /// Whether it gives the window a size that fits the screen instead of its own.
    pub fn snaps(self) -> bool {
        self.fractions().is_some() || matches!(self, Custom | MaximizeHeight | MaximizeWidth | FillAvailableSpace)
    }

    pub fn opposite(self) -> Option<Direction> {
        Some(match self {
            Larger => Smaller,
            Smaller => Larger,
            GrowTop => ShrinkTop,
            GrowBottom => ShrinkBottom,
            GrowLeft => ShrinkLeft,
            GrowRight => ShrinkRight,
            ShrinkTop => GrowTop,
            ShrinkBottom => GrowBottom,
            ShrinkLeft => GrowLeft,
            ShrinkRight => GrowRight,
            MoveUp => MoveDown,
            MoveDown => MoveUp,
            MoveLeft => MoveRight,
            MoveRight => MoveLeft,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub const ALL: [(Anchor, &str); 9] = [
        (Anchor::TopLeft, "Top left"),
        (Anchor::Top, "Top"),
        (Anchor::TopRight, "Top right"),
        (Anchor::Left, "Left"),
        (Anchor::Center, "Center"),
        (Anchor::Right, "Right"),
        (Anchor::BottomLeft, "Bottom left"),
        (Anchor::Bottom, "Bottom"),
        (Anchor::BottomRight, "Bottom right"),
    ];
}

/// A size in percent of the usable screen area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomSize {
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub anchor: Anchor,
}

impl Default for CustomSize {
    fn default() -> Self {
        Self { width: 80.0, height: 80.0, anchor: Anchor::Center }
    }
}

/// One thing that can be done to a window. A cycle goes through its steps, one each time it is chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub direction: Direction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomSize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Action>,
}

impl From<Direction> for Action {
    fn from(direction: Direction) -> Self {
        let custom = (direction == Custom).then(CustomSize::default);
        Self { direction, custom, steps: Vec::new() }
    }
}

impl Action {
    pub fn cycle(steps: &[Direction]) -> Self {
        Self { direction: Cycle, custom: None, steps: steps.iter().map(|&d| d.into()).collect() }
    }

    pub fn label(&self) -> String {
        match (self.direction, self.custom) {
            (Cycle, _) if self.steps.is_empty() => "Empty cycle".into(),
            (Cycle, _) => self.steps.iter().map(Action::label).collect::<Vec<_>>().join(", "),
            (Custom, Some(c)) => format!("{:.0} × {:.0}%", c.width, c.height),
            (d, _) => d.label().into(),
        }
    }
}
