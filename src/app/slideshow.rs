//! Slideshow autoplay.
//!
//! Stills advance after the configured interval; animated images and videos
//! advance after one complete play-through. Random mode shuffles one round at
//! a time without repeats and reshuffles when the round ends.
//!
//! Timing is driven by a short polling tick that only exists while playback is
//! active and unobstructed. The tick measures how long passed since it last
//! ran and pushes the deadline out by that gap, so opening a modal, opening
//! help, or minimizing the window pauses the countdown without extra hooks.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use iced::Task;
use iced::time::Instant;

use crate::app::state::{DisplayedImage, Viewer};
use crate::app::update::{NavTarget, navigate, save_config};
use crate::app::{Message, Shared, Window};
use crate::nav::Nav;

/// How often the slideshow deadline is checked while playing.
pub(crate) const TICK_INTERVAL: Duration = Duration::from_millis(100);

/// A gap between ticks longer than this means the tick subscription was
/// stopped (modal, help, or minimized); the deadline is pushed out by the gap
/// so paused time does not count.
const PAUSE_GAP: Duration = Duration::from_millis(350);

/// Shortest time an animation stays on screen even if one loop is faster.
const MIN_ANIM_HOLD: Duration = Duration::from_secs(1);

/// Safety valve: a file that never becomes displayable is skipped after this.
const LOAD_STALL: Duration = Duration::from_secs(15);

pub(crate) const INTERVAL_MIN: u64 = 1;
pub(crate) const INTERVAL_MAX: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayKind {
    None,
    Placeholder,
    Full,
    Animated,
    Video,
    Error,
}

impl DisplayKind {
    fn of(displayed: &DisplayedImage) -> Self {
        match displayed {
            DisplayedImage::None => Self::None,
            DisplayedImage::Placeholder(_) => Self::Placeholder,
            DisplayedImage::Full { .. } => Self::Full,
            DisplayedImage::Animated { .. } => Self::Animated,
            DisplayedImage::Video { .. } => Self::Video,
            DisplayedImage::Error { .. } => Self::Error,
        }
    }
}

/// Slideshow state kept on a [`Viewer`].
#[derive(Debug, Default)]
pub struct Slideshow {
    /// Whether slideshow playback is currently running.
    pub(crate) playing: bool,
    /// Shuffled order for the current random round. `queue[queue_pos]` is the current image.
    queue: Vec<PathBuf>,
    queue_pos: usize,
    /// The display state the timer was last primed for.
    seen: Option<(DisplayKind, PathBuf)>,
    primed: bool,
    /// When the current still (or error/fallback) should advance.
    deadline: Option<Instant>,
    /// When the current animation or video first appeared.
    shown_at: Option<Instant>,
    /// An automatic advance was issued and is waiting for the display to change.
    advancing: bool,
    last_tick: Option<Instant>,
    /// A placeholder/none has been waiting for its image since this instant.
    loading_since: Option<Instant>,
}

impl Slideshow {
    fn reset_runtime(&mut self) {
        self.queue.clear();
        self.queue_pos = 0;
        self.seen = None;
        self.primed = false;
        self.deadline = None;
        self.shown_at = None;
        self.advancing = false;
        self.last_tick = None;
        self.loading_since = None;
    }

    /// Stop playback and forget all runtime state.
    pub(crate) fn stop(&mut self) {
        self.playing = false;
        self.reset_runtime();
    }
}

/// The configured still-image interval, clamped to the supported range.
pub(crate) fn interval(shared: &Shared) -> Duration {
    Duration::from_secs(
        shared
            .config
            .standard
            .slideshow
            .interval_secs
            .clamp(INTERVAL_MIN, INTERVAL_MAX),
    )
}

/// Toggle slideshow playback on or off.
pub(crate) fn toggle(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    let random = shared.config.standard.slideshow.random;
    let Some(viewer) = win.viewer_mut() else {
        return Task::none();
    };
    if viewer.slideshow.playing {
        stop_playback(viewer, shared);
    } else {
        viewer.slideshow.playing = true;
        viewer.slideshow.reset_runtime();
        if random {
            let current = viewer.nav.current().to_path_buf();
            let files = viewer.nav.files().to_vec();
            start_round_with_current(&mut viewer.slideshow.queue, &files, &current);
            viewer.slideshow.queue_pos = 0;
        }
        if let Some(session) = viewer.video.session.as_mut() {
            // Slideshow advances after one play-through, even if the user's
            // normal video setting is to loop.
            session.set_looping(false);
        }
    }
    Task::none()
}

/// Toggle random order and persist the setting.
pub(crate) fn toggle_random(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    shared.config.standard.slideshow.random = !shared.config.standard.slideshow.random;
    if let Some(viewer) = win.viewer_mut() {
        viewer.slideshow.queue.clear();
        viewer.slideshow.queue_pos = 0;
    }
    save_config(win, shared)
}

/// Toggle wrap-around at the end and persist the setting.
pub(crate) fn toggle_loop(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    shared.config.standard.slideshow.looping = !shared.config.standard.slideshow.looping;
    save_config(win, shared)
}

/// Set the still-image interval (clamped) and persist the setting.
pub(crate) fn set_interval(win: &mut Window, shared: &mut Shared, secs: u64) -> Task<Message> {
    let clamped = secs.clamp(INTERVAL_MIN, INTERVAL_MAX);
    shared.config.standard.slideshow.interval_secs = clamped;
    let new_interval = interval(shared);
    let now = Instant::now();
    if let Some(viewer) = win.viewer_mut()
        && viewer.slideshow.playing
        && matches!(
            DisplayKind::of(&viewer.displayed),
            DisplayKind::Full | DisplayKind::Error
        )
    {
        // Let a changed interval apply to the image currently waiting.
        viewer.slideshow.deadline = Some(now + new_interval);
    }
    save_config(win, shared)
}

/// Stop playback, restoring the user's normal video loop setting.
fn stop_playback(viewer: &mut Viewer, shared: &Shared) {
    viewer.slideshow.stop();
    if let Some(session) = viewer.video.session.as_mut() {
        session.set_looping(shared.config.standard.video.looping);
    }
}

/// Called by the viewer's polling tick while playback is active.
pub(crate) fn tick(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    let still_interval = interval(shared);
    let now = Instant::now();

    {
        let Some(viewer) = win.viewer_mut() else {
            return Task::none();
        };
        if !viewer.slideshow.playing {
            return Task::none();
        }

        if let Some(last) = viewer.slideshow.last_tick {
            let gap = now.saturating_duration_since(last);
            if gap > PAUSE_GAP
                && let Some(deadline) = viewer.slideshow.deadline
            {
                viewer.slideshow.deadline = Some(deadline + gap);
            }
        }
        viewer.slideshow.last_tick = Some(now);

        let kind = DisplayKind::of(&viewer.displayed);
        let key = viewer
            .displayed_path
            .clone()
            .map(|path| (kind, path));

        if viewer.slideshow.advancing {
            if viewer.slideshow.primed && viewer.slideshow.seen == key {
                if viewer.pending_nav.is_none() {
                    // The issued move did not change the display (for example
                    // the target vanished). Re-prime on whatever is shown.
                    viewer.slideshow.advancing = false;
                    viewer.slideshow.primed = false;
                    viewer.slideshow.deadline = None;
                }
                return Task::none();
            }
            viewer.slideshow.advancing = false;
        }

        if !viewer.slideshow.primed || viewer.slideshow.seen != key {
            viewer.slideshow.primed = true;
            viewer.slideshow.seen = key;
            viewer.slideshow.deadline = None;
            viewer.slideshow.shown_at = None;
            viewer.slideshow.loading_since = None;
            match kind {
                DisplayKind::Full | DisplayKind::Error => {
                    viewer.slideshow.shown_at = Some(now);
                    viewer.slideshow.deadline = Some(now + still_interval);
                }
                DisplayKind::Animated => {
                    viewer.slideshow.shown_at = Some(now);
                    // A single-frame animation is just a still; a multi-frame
                    // one waits for its loop to complete.
                    if !viewer.anim_player.is_animating() {
                        viewer.slideshow.deadline = Some(now + still_interval);
                    }
                }
                DisplayKind::Video => {
                    viewer.slideshow.shown_at = Some(now);
                }
                DisplayKind::Placeholder | DisplayKind::None => {
                    viewer.slideshow.loading_since = Some(now);
                }
            }
            return Task::none();
        }

        if matches!(kind, DisplayKind::Placeholder | DisplayKind::None) {
            let since = *viewer.slideshow.loading_since.get_or_insert(now);
            if now.saturating_duration_since(since) < LOAD_STALL {
                return Task::none();
            }
        } else if viewer
            .slideshow
            .deadline
            .is_none_or(|deadline| now < deadline)
        {
            return Task::none();
        }
    }

    advance(win, shared)
}

/// Let an animation's completed loop arm the advance (with a one-second floor
/// so very short animations stay readable).
pub(crate) fn anim_cycle_completed(win: &mut Window) {
    let now = Instant::now();
    let Some(viewer) = win.viewer_mut() else {
        return;
    };
    if !viewer.slideshow.playing || viewer.slideshow.advancing {
        return;
    }
    if !matches!(viewer.displayed, DisplayedImage::Animated { .. }) {
        return;
    }
    let shown_at = viewer.slideshow.shown_at.unwrap_or(now);
    let at = (shown_at + MIN_ANIM_HOLD).max(now);
    viewer.slideshow.deadline = Some(at);
}

/// Let a video that reached its end advance the slideshow.
pub(crate) fn video_finished(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    let active = win
        .viewer()
        .is_some_and(|viewer| viewer.slideshow.playing && !viewer.slideshow.advancing);
    if !active {
        return Task::none();
    }
    advance(win, shared)
}

enum Plan {
    Stop,
    Stay,
    Go(usize),
}

/// Move to the next image in order (or in the shuffled round).
fn advance(win: &mut Window, shared: &mut Shared) -> Task<Message> {
    let random = shared.config.standard.slideshow.random;
    let looping = shared.config.standard.slideshow.looping;

    let plan = {
        let Some(viewer) = win.viewer_mut() else {
            return Task::none();
        };
        if !viewer.slideshow.playing {
            return Task::none();
        }
        let len = viewer.nav.len();
        if len <= 1 {
            Plan::Stop
        } else if random {
            next_random(viewer, looping)
        } else {
            let cursor = viewer.nav.cursor();
            if cursor + 1 < len {
                Plan::Go(cursor + 1)
            } else if looping {
                Plan::Go(0)
            } else {
                Plan::Stop
            }
        }
    };

    match plan {
        Plan::Stop => {
            if let Some(viewer) = win.viewer_mut() {
                stop_playback(viewer, shared);
            }
            Task::none()
        }
        Plan::Stay => {
            let now = Instant::now();
            if let Some(viewer) = win.viewer_mut() {
                viewer.slideshow.advancing = false;
                viewer.slideshow.deadline = Some(now + interval(shared));
            }
            Task::none()
        }
        Plan::Go(index) => {
            if let Some(viewer) = win.viewer_mut() {
                viewer.slideshow.deadline = None;
                viewer.slideshow.advancing = true;
            }
            navigate(win, shared, NavTarget::Index(index))
        }
    }
}

fn next_random(viewer: &mut Viewer, looping: bool) -> Plan {
    sync_random_queue(&mut viewer.slideshow, &viewer.nav);
    if viewer.slideshow.queue_pos + 1 < viewer.slideshow.queue.len() {
        let next = viewer.slideshow.queue[viewer.slideshow.queue_pos + 1].clone();
        if let Some(index) = viewer.nav.files().iter().position(|path| *path == next) {
            viewer.slideshow.queue_pos += 1;
            return Plan::Go(index);
        }
        return Plan::Stay;
    }
    if !looping {
        return Plan::Stop;
    }
    // Round finished: reshuffle all files, never starting with the image
    // that just ended the previous round.
    let current = viewer.nav.current().to_path_buf();
    let mut round = viewer.nav.files().to_vec();
    shuffle(&mut round);
    if round.len() > 1 && round[0] == current {
        let mut state = random_state();
        let swap_with = 1 + rng_below(&mut state, round.len() - 1);
        round.swap(0, swap_with);
    }
    let next = round[0].clone();
    viewer.slideshow.queue = round;
    viewer.slideshow.queue_pos = 0;
    match viewer.nav.files().iter().position(|path| *path == next) {
        Some(index) => Plan::Go(index),
        None => Plan::Stay,
    }
}

fn start_round_with_current(queue: &mut Vec<PathBuf>, files: &[PathBuf], current: &Path) {
    let mut rest: Vec<PathBuf> = files
        .iter()
        .filter(|path| path.as_path() != current)
        .cloned()
        .collect();
    shuffle(&mut rest);
    queue.clear();
    queue.push(current.to_path_buf());
    queue.extend(rest);
}

/// Keep the shuffled round aligned with the current image and folder listing.
fn sync_random_queue(slideshow: &mut Slideshow, nav: &Nav) {
    let files = nav.files();
    let current = nav.current().to_path_buf();
    let queue_has_all = slideshow.queue.len() == files.len()
        && files.iter().all(|file| slideshow.queue.contains(file));

    match slideshow.queue.iter().position(|path| *path == current) {
        Some(pos) if pos >= slideshow.queue_pos => slideshow.queue_pos = pos,
        _ => {
            // Not in the queue, or jumped back to an already-shown image:
            // start a fresh round anchored on the current image.
            start_round_with_current(&mut slideshow.queue, files, &current);
            slideshow.queue_pos = 0;
            return;
        }
    }

    if queue_has_all {
        return;
    }

    // Folder contents changed mid-round: keep the unseen tail in order, drop
    // vanished files, and randomly insert files new to this round.
    let shown: HashSet<PathBuf> = slideshow
        .queue
        .iter()
        .take(slideshow.queue_pos + 1)
        .cloned()
        .collect();
    let mut tail: Vec<PathBuf> = slideshow
        .queue
        .iter()
        .skip(slideshow.queue_pos + 1)
        .filter(|path| path.as_path() != current.as_path() && files.contains(path))
        .cloned()
        .collect();
    let mut additions: Vec<PathBuf> = files
        .iter()
        .filter(|path| {
            path.as_path() != current.as_path()
                && !shown.contains(*path)
                && !tail.contains(*path)
        })
        .cloned()
        .collect();
    shuffle(&mut additions);
    let mut state = random_state();
    for addition in additions {
        let at = rng_below(&mut state, tail.len() + 1);
        tail.insert(at, addition);
    }
    let mut queue = Vec::with_capacity(files.len());
    queue.push(current);
    queue.extend(tail);
    slideshow.queue = queue;
    slideshow.queue_pos = 0;
}

fn random_state() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static SALT: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(SALT.fetch_add(1, Ordering::Relaxed));
    hasher.finish() | 1
}

fn next_random(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn rng_below(state: &mut u64, bound: usize) -> usize {
    if bound <= 1 {
        0
    } else {
        (next_random(state) as usize) % bound
    }
}

fn shuffle(paths: &mut [PathBuf]) {
    if paths.len() < 2 {
        return;
    }
    let mut state = random_state();
    for i in (1..paths.len()).rev() {
        let j = rng_below(&mut state, i + 1);
        paths.swap(i, j);
    }
}

/// Whether forcing a video to play once during a slideshow is needed.
/// Used when starting a video while playback is running.
pub(crate) fn video_should_loop(viewer: &Viewer, configured: bool) -> bool {
    configured && !viewer.slideshow.playing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::AnimPlayer;
    use crate::app::state::DisplayedImage;
    use crate::app::test_support::viewing_app;
    use crate::media::pipeline::Source;

    fn viewer(files: &[&str], cursor: usize) -> Viewer {
        let paths: Vec<PathBuf> = files.iter().map(|s| PathBuf::from(*s)).collect();
        let nav = Nav::new(paths, Path::new(files[cursor])).unwrap();
        Viewer::new(nav, Source::Fs, AnimPlayer::new())
    }

    #[test]
    fn shuffle_keeps_every_file_once() {
        let mut paths: Vec<PathBuf> = (0..32)
            .map(|i| PathBuf::from(format!("{i:02}.png")))
            .collect();
        let mut before = paths.clone();
        shuffle(&mut paths);
        before.sort();
        paths.sort();
        assert_eq!(before, paths);
    }

    #[test]
    fn start_round_starts_with_current_and_holds_each_file_once() {
        let files: Vec<PathBuf> = ["a.png", "b.png", "c.png", "d.png"]
            .iter()
            .map(|s| PathBuf::from(*s))
            .collect();
        let current = PathBuf::from("c.png");
        let mut queue = Vec::new();
        start_round_with_current(&mut queue, &files, &current);
        assert_eq!(queue[0], current);
        let mut sorted = queue.clone();
        sorted.sort();
        let mut expected = files.clone();
        expected.sort();
        assert_eq!(sorted, expected);
    }

    #[test]
    fn random_round_visits_every_image_once_without_repeating() {
        let mut v = viewer(&["a.png", "b.png", "c.png", "d.png", "e.png"], 0);
        v.slideshow.playing = true;
        let files = v.nav.files().to_vec();
        start_round_with_current(&mut v.slideshow.queue, &files, v.nav.current());
        let mut visited = vec![v.nav.current().to_path_buf()];
        loop {
            match next_random(&mut v, false) {
                Plan::Go(index) => {
                    v.nav.set_cursor(index);
                    let path = v.nav.current().to_path_buf();
                    assert!(!visited.contains(&path));
                    visited.push(path);
                }
                Plan::Stop => break,
                Plan::Stay => panic!("unexpected stay in a full queue"),
            }
        }
        assert_eq!(visited.len(), files.len());
    }

    #[test]
    fn reshuffled_round_does_not_start_with_the_previous_last() {
        let mut v = viewer(&["a.png", "b.png", "c.png", "d.png"], 0);
        v.slideshow.playing = true;
        let files = v.nav.files().to_vec();
        start_round_with_current(&mut v.slideshow.queue, &files, v.nav.current());
        let last_pos = v.slideshow.queue.len() - 1;
        v.slideshow.queue_pos = last_pos;
        let last = v.slideshow.queue[last_pos].clone();
        let nav_index = v.nav.files().iter().position(|p| *p == last).unwrap();
        v.nav.set_cursor(nav_index);
        match next_random(&mut v, true) {
            Plan::Go(index) => assert_ne!(v.nav.files()[index], last),
            Plan::Stop | Plan::Stay => panic!("expected a fresh round"),
        }
    }

    #[test]
    fn advance_without_loop_stops_at_the_last_image() {
        let mut app = viewing_app(&["a.png", "b.png"], 1);
        app.shared.config.standard.slideshow.looping = false;
        app.window.viewer_mut().unwrap().slideshow.playing = true;
        let _ = advance(&mut app.window, &mut app.shared);
        assert!(!app.window.viewer().unwrap().slideshow.playing);
    }

    #[test]
    fn tick_extends_the_deadline_across_a_pause_gap() {
        let mut app = viewing_app(&["a.png", "b.png"], 0);
        let now = Instant::now();
        let before = now + Duration::from_secs(5);
        {
            let v = app.window.viewer_mut().unwrap();
            let current = v.nav.current().to_path_buf();
            v.slideshow.playing = true;
            v.slideshow.primed = true;
            v.displayed = DisplayedImage::Full {
                original_size: (10, 10),
                rotated: None,
            };
            v.displayed_path = Some(current.clone());
            v.slideshow.seen = Some((DisplayKind::Full, current));
            v.slideshow.deadline = Some(before);
            v.slideshow.last_tick = Some(now - Duration::from_secs(1));
        }
        let _ = tick(&mut app.window, &mut app.shared);
        let after = app.window.viewer().unwrap().slideshow.deadline.unwrap();
        assert!(after > before);
    }

    #[test]
    fn anim_cycle_arms_at_least_one_second_after_shown() {
        let mut app = viewing_app(&["a.png"], 0);
        let now = Instant::now();
        {
            let v = app.window.viewer_mut().unwrap();
            v.slideshow.playing = true;
            v.displayed = DisplayedImage::Animated {
                original_size: (10, 10),
            };
            v.slideshow.shown_at = Some(now);
        }
        anim_cycle_completed(&mut app.window);
        let deadline = app.window.viewer().unwrap().slideshow.deadline.unwrap();
        assert!(deadline >= now + MIN_ANIM_HOLD);
    }

    #[test]
    fn slideshow_overrides_video_looping() {
        let mut v = viewer(&["a.png"], 0);
        assert!(video_should_loop(&v, true));
        assert!(!video_should_loop(&v, false));
        v.slideshow.playing = true;
        assert!(!video_should_loop(&v, true));
    }
}
