//! Pinned workouts (ADR 0022): up to three workouts, known by title, started with one tap from the
//! latest session with that title. Stored in the workspace doc's `workout_pins` map (title key →
//! mergeable map of `title`, `icon`, `position`, `deleted_at`), so they sync like saved views and
//! two devices pinning the same title end up with one pin.

use loro::{LoroMap, LoroValue, ValueOrContainer};

use crate::date::Date;
use crate::projection::{DELETED_AT, TITLE, meta_str};
use crate::store::{Store, now_millis};
use crate::workouts::name_key;
use crate::{Error, Result};

const ICON: &str = "icon";
const POSITION: &str = "position";

/// At most this many pins show.
pub const MAX_PINS: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct WorkoutPin {
    /// As it was pinned.
    pub title: String,
    /// One of the apps' pin icons, by name; an app shows its default for one it doesn't know.
    pub icon: String,
}

impl Store {
    /// Pinned workouts in order, at most [`MAX_PINS`] (two devices may pin more at once; the
    /// first ones win).
    pub fn workout_pins(&self) -> Vec<WorkoutPin> {
        self.live_pins()
            .into_iter()
            .take(MAX_PINS)
            .map(|(_, m)| WorkoutPin {
                title: meta_str(&m, TITLE).unwrap_or_default(),
                icon: meta_str(&m, ICON).unwrap_or_default(),
            })
            .collect()
    }

    /// The pin for workouts titled `title` (case and spacing ignored), if pinned.
    pub fn workout_pin(&self, title: &str) -> Option<WorkoutPin> {
        let key = name_key(title);
        self.workout_pins()
            .into_iter()
            .find(|p| name_key(&p.title) == key)
    }

    /// Pins workouts titled `title` with `icon`, last in line; when already pinned, only the icon
    /// changes. Untitled workouts can't be pinned, and nor can a fourth one. Undoable.
    pub fn pin_workout(&self, title: &str, icon: &str) -> Result<()> {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return Err(Error::Invalid("Name the workout to pin it.".into()));
        }
        let key = name_key(&title);
        let live = self.live_pins();
        if let Some((_, pin)) = live.iter().find(|(k, _)| *k == key) {
            return self.transact(|| Ok(pin.insert(ICON, icon)?));
        }
        if live.len() >= MAX_PINS {
            return Err(Error::Invalid(format!(
                "{MAX_PINS} pins at most: unpin one first."
            )));
        }
        let position = live.iter().map(|(_, m)| position_of(m)).fold(-1.0, f64::max) + 1.0;
        self.transact(|| {
            let pin = self.workout_pins.ensure_mergeable_map(&key)?;
            if pin.get(DELETED_AT).is_some() {
                pin.delete(DELETED_AT)?;
            }
            pin.insert(TITLE, title.as_str())?;
            pin.insert(ICON, icon)?;
            pin.insert(POSITION, position)?;
            Ok(())
        })
    }

    /// Unpins workouts titled `title`; their sessions stay. Undoable.
    pub fn unpin_workout(&self, title: &str) -> Result<()> {
        let key = name_key(title);
        let pin = self
            .live_pins()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, m)| m)
            .ok_or_else(|| Error::NotFound(title.to_owned()))?;
        self.transact(|| Ok(pin.insert(DELETED_AT, now_millis())?))
    }

    /// Pins workouts titled `title` in the place of the pin `old`, as one undoable change: how a new
    /// pin gets in when there are [`MAX_PINS`] already.
    pub fn replace_pin(&self, old: &str, title: &str, icon: &str) -> Result<()> {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return Err(Error::Invalid("Name the workout to pin it.".into()));
        }
        let (old_key, key) = (name_key(old), name_key(&title));
        let live = self.live_pins();
        // Pinned already: there's nothing to make room for.
        if live.iter().any(|(k, _)| *k == key) {
            return self.pin_workout(&title, icon);
        }
        let old_pin = live
            .into_iter()
            .find(|(k, _)| *k == old_key)
            .map(|(_, m)| m)
            .ok_or_else(|| Error::NotFound(old.to_owned()))?;
        let position = position_of(&old_pin);
        self.transact(|| {
            old_pin.insert(DELETED_AT, now_millis())?;
            let pin = self.workout_pins.ensure_mergeable_map(&key)?;
            if pin.get(DELETED_AT).is_some() {
                pin.delete(DELETED_AT)?;
            }
            pin.insert(TITLE, title.as_str())?;
            pin.insert(ICON, icon)?;
            pin.insert(POSITION, position)?;
            Ok(())
        })
    }

    /// Starts a workout from a pin, on `date`: a copy of the latest session titled `title`, with
    /// its exercises and nothing ticked. When that latest session is already on `date` (started
    /// earlier today), it's that one. Returns the session's id.
    pub fn start_pinned(&self, title: &str, date: &str) -> Result<String> {
        let day = Date::parse(date)?.to_string();
        let key = name_key(title);
        let latest = self
            .workouts()?
            .into_iter()
            .find(|w| name_key(&w.title) == key)
            .ok_or_else(|| Error::NotFound(title.to_owned()))?;
        if latest.date == day {
            return Ok(latest.id);
        }
        self.repeat_workout(&latest.id, &day)
    }

    /// (title key, map) of pins not unpinned, in order.
    fn live_pins(&self) -> Vec<(String, LoroMap)> {
        let mut out = Vec::new();
        self.workout_pins.for_each(|key, value| {
            if let ValueOrContainer::Container(loro::Container::Map(m)) = value
                && m.get(DELETED_AT).is_none()
            {
                out.push((key.to_owned(), m));
            }
        });
        out.sort_by(|(a, x), (b, y)| {
            position_of(x)
                .partial_cmp(&position_of(y))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(b))
        });
        out
    }
}

fn position_of(pin: &LoroMap) -> f64 {
    match pin.get(POSITION) {
        Some(ValueOrContainer::Value(LoroValue::Double(p))) => p,
        _ => 0.0,
    }
}
