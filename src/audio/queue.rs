//! Playback queue and repeat state machine.
//!
//! The queue is deliberately free of audio I/O so every repeat rule can be
//! unit-tested. It models the sequence of ayahs of one surah; the player layer
//! asks what should play next when the current ayah or clip finishes.

use serde::{Deserialize, Serialize};

use crate::app::Language;

/// How many times an ayah is played in total. `Finite(n)` is clamped to
/// `1..=10`; `Infinite` loops until the listener stops or changes repeat mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatTimes {
    Finite(u8),
    Infinite,
}

impl RepeatTimes {
    pub const MIN_FINITE: u8 = 1;
    pub const MAX_FINITE: u8 = 10;

    pub fn finite(times: u8) -> Self {
        Self::Finite(times.clamp(Self::MIN_FINITE, Self::MAX_FINITE))
    }

    /// How many total plays are allowed, or `None` for infinite.
    pub fn total(self) -> Option<u8> {
        match self {
            Self::Finite(times) => Some(times.clamp(Self::MIN_FINITE, Self::MAX_FINITE)),
            Self::Infinite => None,
        }
    }

    pub fn is_infinite(self) -> bool {
        matches!(self, Self::Infinite)
    }
}

/// Repeat mode selected by the listener.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    /// Play through once.
    #[default]
    Off,
    /// Repeat the current ayah.
    Ayah { times: RepeatTimes },
    /// Loop through a closed range of ayahs, `start..=end`.
    Range { start: u16, end: u16 },
}

impl RepeatMode {
    pub fn is_off(&self) -> bool {
        matches!(self, Self::Off)
    }

    /// Clamp a range to valid 1-based ayahs, swapping inverted bounds.
    pub fn range(start: u16, end: u16, ayah_count: u16) -> Self {
        let last = ayah_count.max(1);
        let mut start = start.clamp(1, last);
        let mut end = end.clamp(1, last);
        if start > end {
            std::mem::swap(&mut start, &mut end);
        }
        Self::Range { start, end }
    }

    /// Short label for the repeat button badge (standalone numeric widget, so
    /// digits stay in logical LTR order in both locales).
    pub fn badge(&self) -> Option<String> {
        self.badge_for(crate::ui::i18n::current_language())
    }

    pub fn badge_for(&self, lang: Language) -> Option<String> {
        match self {
            Self::Off => None,
            Self::Ayah {
                times: RepeatTimes::Finite(times),
            } => Some(crate::ui::num_ltr_for(lang, format_args!("{times}×"))),
            Self::Ayah {
                times: RepeatTimes::Infinite,
            } => Some("∞".to_owned()),
            Self::Range { start, end } => {
                if start == end {
                    Some(crate::ui::num_ltr_for(lang, start))
                } else {
                    Some(crate::ui::num_ltr_for(lang, format_args!("{start}-{end}")))
                }
            }
        }
    }

    pub fn label(&self) -> String {
        self.label_for(crate::ui::i18n::current_language())
    }

    pub fn label_for(&self, lang: Language) -> String {
        use crate::ui::i18n;
        match self {
            Self::Off => i18n::tr(lang, "repeat.off").to_owned(),
            Self::Ayah {
                times: RepeatTimes::Finite(times),
            } => i18n::t_args_for(
                lang,
                "repeat.ayah_times",
                &[("n", &crate::ui::num_for(lang, times))],
            ),
            Self::Ayah {
                times: RepeatTimes::Infinite,
            } => i18n::tr(lang, "repeat.ayah_infinite").to_owned(),
            Self::Range { start, end } => i18n::t_args_for(
                lang,
                "repeat.range",
                &[
                    ("start", &crate::ui::num_for(lang, start)),
                    ("end", &crate::ui::num_for(lang, end)),
                ],
            ),
        }
    }
}

/// What the player should do after the current ayah or clip finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueAction {
    /// Play this ayah. `replay` is true when it is the same ayah again.
    Play { ayah: u16, replay: bool },
    /// The surah is complete and playback should stop.
    Finished,
}

/// The sequence of ayahs for one surah plus repeat state.
#[derive(Clone, Debug)]
pub struct PlaybackQueue {
    first: u16,
    last: u16,
    current: u16,
    repeat: RepeatMode,
    /// Completions of the current ayah counted toward `RepeatMode::Ayah`.
    plays_done: u8,
}

impl PlaybackQueue {
    pub fn new(ayah_count: u16) -> Self {
        let last = ayah_count.max(1);
        Self {
            first: 1,
            last,
            current: 1,
            repeat: RepeatMode::Off,
            plays_done: 0,
        }
    }

    pub fn ayah_count(&self) -> u16 {
        self.last
    }

    pub fn current(&self) -> u16 {
        self.current
    }

    pub fn repeat(&self) -> &RepeatMode {
        &self.repeat
    }

    /// Replace the repeat mode. Counters for the current ayah restart.
    pub fn set_repeat(&mut self, mode: RepeatMode) -> RepeatMode {
        let clamped = match mode {
            RepeatMode::Range { start, end } => RepeatMode::range(start, end, self.last),
            RepeatMode::Ayah { times } => RepeatMode::Ayah {
                times: match times {
                    RepeatTimes::Finite(times) => RepeatTimes::finite(times),
                    RepeatTimes::Infinite => RepeatTimes::Infinite,
                },
            },
            RepeatMode::Off => RepeatMode::Off,
        };
        self.repeat = clamped.clone();
        self.plays_done = 0;
        clamped
    }

    /// Jump to an ayah, clamped to `1..=ayah_count`. Resets repeat counters.
    pub fn jump_to(&mut self, ayah: u16) -> u16 {
        self.current = ayah.clamp(self.first, self.last);
        self.plays_done = 0;
        self.current
    }

    pub fn next_ayah(&self) -> Option<u16> {
        (self.current < self.last).then_some(self.current + 1)
    }

    pub fn previous_ayah(&self) -> Option<u16> {
        (self.current > self.first).then_some(self.current - 1)
    }

    /// Manual "next": moves forward unless already at the last ayah.
    pub fn skip_next(&mut self) -> Option<u16> {
        let next = self.next_ayah()?;
        self.current = next;
        self.plays_done = 0;
        Some(next)
    }

    /// Manual "previous": moves back unless already at the first ayah.
    pub fn skip_previous(&mut self) -> Option<u16> {
        let previous = self.previous_ayah()?;
        self.current = previous;
        self.plays_done = 0;
        Some(previous)
    }

    /// Advance to an explicit ayah (used by the full-surah timeline where the
    /// position, not the queue, determines the active ayah).
    pub fn follow_timeline(&mut self, ayah: u16) {
        let ayah = ayah.clamp(self.first, self.last);
        if ayah != self.current {
            self.current = ayah;
            self.plays_done = 0;
        }
    }

    /// Which ayah would play next, for the up-next list and prefetching.
    /// Returns `None` when the surah ends after the current ayah.
    pub fn peek_next(&self) -> Option<PeekNext> {
        match &self.repeat {
            RepeatMode::Off => self.next_ayah().map(|ayah| PeekNext {
                ayah,
                replay: false,
            }),
            RepeatMode::Ayah { times } => {
                let total = times.total();
                let repeats_left = match total {
                    Some(total) => (self.plays_done + 1) < total,
                    None => true,
                };
                if repeats_left {
                    Some(PeekNext {
                        ayah: self.current,
                        replay: true,
                    })
                } else {
                    self.next_ayah().map(|ayah| PeekNext {
                        ayah,
                        replay: false,
                    })
                }
            }
            RepeatMode::Range { start, end } => {
                let (start, end) = (*start, *end);
                if self.current < end {
                    Some(PeekNext {
                        ayah: self.current + 1,
                        replay: false,
                    })
                } else {
                    Some(PeekNext {
                        ayah: start,
                        replay: start == self.current,
                    })
                }
            }
        }
    }

    /// Called when the current ayah has finished playing. Mutates the queue
    /// to the next state and returns the action the player should take.
    pub fn on_finished(&mut self) -> QueueAction {
        let repeat = self.repeat.clone();
        match repeat {
            RepeatMode::Off => self.advance_or_finish(),
            RepeatMode::Ayah { times } => {
                self.plays_done = self.plays_done.saturating_add(1);
                let keep_playing = match times.total() {
                    Some(total) => self.plays_done < total,
                    None => true,
                };
                if keep_playing {
                    QueueAction::Play {
                        ayah: self.current,
                        replay: true,
                    }
                } else {
                    // Repeat-ayah applies to the ayah that was current when the
                    // mode was chosen. Once its repeats are done, normal
                    // playback continues.
                    self.repeat = RepeatMode::Off;
                    self.plays_done = 0;
                    self.advance_or_finish()
                }
            }
            RepeatMode::Range { start, end } => {
                let (start, end) = (
                    start.min(self.last).max(self.first),
                    end.min(self.last).max(self.first),
                );
                if self.current < end {
                    self.current += 1;
                    self.plays_done = 0;
                    QueueAction::Play {
                        ayah: self.current,
                        replay: false,
                    }
                } else {
                    let replay = self.current == start;
                    self.current = start;
                    self.plays_done = 0;
                    QueueAction::Play {
                        ayah: start,
                        replay,
                    }
                }
            }
        }
    }

    fn advance_or_finish(&mut self) -> QueueAction {
        if self.current < self.last {
            self.current += 1;
            self.plays_done = 0;
            QueueAction::Play {
                ayah: self.current,
                replay: false,
            }
        } else {
            self.plays_done = 0;
            QueueAction::Finished
        }
    }
}

/// Next ayah preview used by the queue list and prefetch logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeekNext {
    pub ayah: u16,
    pub replay: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(count: u16) -> PlaybackQueue {
        PlaybackQueue::new(count)
    }

    #[test]
    fn plays_through_and_finishes_at_last_ayah() {
        let mut q = queue(3);
        assert_eq!(q.current(), 1);
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: false
            }
        );
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 3,
                replay: false
            }
        );
        assert_eq!(q.on_finished(), QueueAction::Finished);
        assert_eq!(q.current(), 3);
        assert_eq!(q.current, 3);
    }

    #[test]
    fn finite_repeat_plays_total_number_of_times() {
        let mut q = queue(3);
        q.jump_to(2);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::finite(3),
        });
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: true
            }
        );
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: true
            }
        );
        // Third play completes the repeat and continues to ayah 3.
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 3,
                replay: false
            }
        );
        assert_eq!(q.repeat(), &RepeatMode::Off);
        assert_eq!(q.on_finished(), QueueAction::Finished);
    }

    #[test]
    fn finite_repeat_once_behaves_like_no_repeat() {
        let mut q = queue(2);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::finite(1),
        });
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: false
            }
        );
    }

    #[test]
    fn finite_repeat_clamps_times() {
        assert_eq!(RepeatTimes::finite(0), RepeatTimes::Finite(1));
        assert_eq!(RepeatTimes::finite(99), RepeatTimes::Finite(10));
        let mut q = queue(2);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::Finite(42),
        });
        assert_eq!(
            q.repeat(),
            &RepeatMode::Ayah {
                times: RepeatTimes::Finite(10)
            }
        );
        for _ in 0..9 {
            assert_eq!(
                q.on_finished(),
                QueueAction::Play {
                    ayah: 1,
                    replay: true
                }
            );
        }
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: false
            }
        );
    }

    #[test]
    fn infinite_repeat_stays_on_the_same_ayah() {
        let mut q = queue(2);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::Infinite,
        });
        for _ in 0..20 {
            assert_eq!(
                q.on_finished(),
                QueueAction::Play {
                    ayah: 1,
                    replay: true
                }
            );
        }
        assert_eq!(
            q.peek_next(),
            Some(PeekNext {
                ayah: 1,
                replay: true
            })
        );
        // Manual next breaks out of the repetition.
        assert_eq!(q.skip_next(), Some(2));
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: true
            }
        );
    }

    #[test]
    fn range_repeat_loops_within_bounds() {
        let mut q = queue(10);
        q.jump_to(3);
        let mode = q.set_repeat(RepeatMode::Range { start: 4, end: 6 });
        assert_eq!(mode, RepeatMode::Range { start: 4, end: 6 });
        // Starting before the range walks forward into it.
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 4,
                replay: false
            }
        );
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 5,
                replay: false
            }
        );
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 6,
                replay: false
            }
        );
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 4,
                replay: false
            }
        );
        assert_eq!(
            q.peek_next(),
            Some(PeekNext {
                ayah: 5,
                replay: false
            })
        );
    }

    #[test]
    fn single_ayah_range_replays_same_ayah() {
        let mut q = queue(10);
        q.jump_to(5);
        q.set_repeat(RepeatMode::Range { start: 5, end: 5 });
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 5,
                replay: true
            }
        );
        assert_eq!(
            q.peek_next(),
            Some(PeekNext {
                ayah: 5,
                replay: true
            })
        );
    }

    #[test]
    fn range_is_clamped_and_swapped() {
        let mut q = queue(5);
        let mode = q.set_repeat(RepeatMode::Range { start: 9, end: 0 });
        assert_eq!(mode, RepeatMode::Range { start: 1, end: 5 });
        q.jump_to(5);
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 1,
                replay: false
            }
        );
    }

    #[test]
    fn manual_skips_reset_repeat_counters() {
        let mut q = queue(4);
        q.jump_to(2);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::finite(4),
        });
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: true
            }
        );
        assert_eq!(q.skip_next(), Some(3));
        for _ in 0..3 {
            assert_eq!(
                q.on_finished(),
                QueueAction::Play {
                    ayah: 3,
                    replay: true
                }
            );
        }
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 4,
                replay: false
            }
        );
        assert_eq!(q.repeat(), &RepeatMode::Off);
        assert_eq!(q.skip_previous(), Some(3));
        assert_eq!(q.skip_next(), Some(4));
        assert_eq!(q.skip_next(), None);
        assert_eq!(q.jump_to(99), 4);
    }

    #[test]
    fn timeline_follow_resets_counters_only_on_change() {
        let mut q = queue(4);
        q.set_repeat(RepeatMode::Ayah {
            times: RepeatTimes::finite(3),
        });
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 1,
                replay: true
            }
        );
        q.follow_timeline(1);
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 1,
                replay: true
            }
        );
        q.follow_timeline(2);
        assert_eq!(
            q.on_finished(),
            QueueAction::Play {
                ayah: 2,
                replay: true
            }
        );
    }

    #[test]
    fn badges_and_labels() {
        let ar = Language::Arabic;
        let en = Language::English;
        assert_eq!(RepeatMode::Off.badge_for(ar), None);
        assert_eq!(RepeatMode::Off.label_for(ar), "إيقاف التكرار");
        assert_eq!(RepeatMode::Off.label_for(en), "Repeat off");
        let ayah = RepeatMode::Ayah {
            times: RepeatTimes::finite(4),
        };
        // Badges are standalone widgets: logical LTR digits in both locales.
        assert_eq!(ayah.badge_for(ar).as_deref(), Some("4×"));
        assert_eq!(ayah.badge_for(en).as_deref(), Some("4×"));
        assert_eq!(ayah.label_for(ar), "تكرار الآية 4 مرة");
        assert_eq!(ayah.label_for(en), "Repeat ayah 4 times");
        let infinite = RepeatMode::Ayah {
            times: RepeatTimes::Infinite,
        };
        assert_eq!(infinite.badge_for(ar).as_deref(), Some("∞"));
        let range = RepeatMode::Range { start: 2, end: 5 };
        assert_eq!(range.badge_for(ar).as_deref(), Some("2-5"));
        assert_eq!(range.badge_for(en).as_deref(), Some("2-5"));
        assert_eq!(range.label_for(ar), "تكرار الآيات 2 إلى 5");
        assert_eq!(range.label_for(en), "Repeat ayahs 2 to 5");
        assert_eq!(
            RepeatMode::Range { start: 7, end: 7 }
                .badge_for(en)
                .as_deref(),
            Some("7")
        );
    }

    #[test]
    fn ayah_count_of_zero_is_treated_as_one() {
        let mut q = queue(0);
        assert_eq!(q.current(), 1);
        assert_eq!(q.on_finished(), QueueAction::Finished);
    }
}
