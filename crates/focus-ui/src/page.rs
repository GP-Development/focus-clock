//! The pages the main area can show.

/// A page of the dashboard. The clock page is the original CHRONOS layout; the others replace its centre panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    /// Big clock, date and day/year progress.
    #[default]
    Clock,
    /// Countdown timers.
    Timers,
    /// Stopwatch with laps.
    Stopwatch,
    /// Focus mode (Pomodoro).
    Focus,
    /// World clock.
    World,
    /// Sun and moon for a manually configured location (M7).
    Sky,
    /// Interactive universe: sky dome, Solar System, stars, galaxies (M8).
    Stars,
}

impl Page {
    /// All pages in tab order.
    pub const ALL: [Self; 7] = [
        Self::Clock,
        Self::Timers,
        Self::Stopwatch,
        Self::Focus,
        Self::World,
        Self::Sky,
        Self::Stars,
    ];

    /// Upper-case tab label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "CLOCK",
            Self::Timers => "TIMERS",
            Self::Stopwatch => "STOPWATCH",
            Self::Focus => "FOCUS",
            Self::World => "WORLD",
            Self::Sky => "SKY",
            Self::Stars => "STARS",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// The next page, wrapping around.
    #[must_use]
    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    /// The previous page, wrapping around.
    #[must_use]
    pub fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycling_visits_every_page_and_wraps_both_ways() {
        let mut p = Page::Clock;
        let mut seen = vec![p];
        for _ in 0..Page::ALL.len() - 1 {
            p = p.next();
            seen.push(p);
        }
        assert_eq!(seen, Page::ALL);
        assert_eq!(p.next(), Page::Clock);
        assert_eq!(Page::Clock.prev(), Page::Stars);
        for page in Page::ALL {
            assert_eq!(page.next().prev(), page);
        }
    }
}
