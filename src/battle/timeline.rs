//! The battle timeline: the events of a simulated battle at the full timeline level (the tap
//! events included), as the matrix with a timeline reads them. An observer whose `EVENTS` is true receives
//! them; the battle builds no event for any other observer, so the ranking path pays nothing.

use super::{AEGISLASH_SHIELD, AEGISLASH_SHIELD_GAIN, Battle, Observer};
use crate::damage::Type;
use crate::pokemon::{MoveId, Pokemon};

/// The stat change part of a move event's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffKind {
    /// A move whose own attack or defense stage is above 0.
    Buff,
    Debuff,
}

/// What a timeline event shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// The tap of a fast move decision.
    TapInteraction,
    /// One swipe of a charged move minigame (of the move's type).
    Swipe(Type),
    /// A fast move, with the stat change that it applied.
    Fast(Type, Option<BuffKind>),
    Charged(Type, Option<BuffKind>),
    Shield,
    /// Mimikyu's disguise.
    ShieldSpecial,
    Faint,
    SwitchAvailable,
    /// An "hp" form change.
    FormChange,
}

impl EventKind {
    /// The PvPoke event type ("fast water buff", "tap interaction", "shield", ...).
    pub fn type_name(&self) -> String {
        let moved = |kind: &str, t: Type, b: &Option<BuffKind>| {
            let buff = match b {
                Some(BuffKind::Buff) => " buff",
                Some(BuffKind::Debuff) => " debuff",
                None => "",
            };
            format!("{kind} {}{buff}", t.as_str())
        };
        match self {
            EventKind::TapInteraction => "tap interaction".to_string(),
            EventKind::Swipe(t) => format!("tap {}", t.as_str()),
            EventKind::Fast(t, b) => moved("fast", *t, b),
            EventKind::Charged(t, b) => moved("charged", *t, b),
            EventKind::Shield => "shield".to_string(),
            EventKind::ShieldSpecial => "shieldSpecial".to_string(),
            EventKind::Faint => "faint".to_string(),
            EventKind::SwitchAvailable => "switchAvailable".to_string(),
            EventKind::FormChange => "formChange".to_string(),
        }
    }

    /// Whether the event is a display-only tap event.
    pub fn is_tap(&self) -> bool {
        matches!(self, EventKind::TapInteraction | EventKind::Swipe(_))
    }
}

/// One value of an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f64),
    Text(String),
}

/// One event of the battle timeline. `values` defaults to `[0]`; `forms` are the species names of both slots
/// after the event.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEvent {
    pub kind: EventKind,
    pub name: String,
    pub actor: usize,
    /// Milliseconds.
    pub time: i32,
    pub turn: i32,
    pub values: Vec<Value>,
    pub editable: bool,
    pub forms: [String; 2],
}

/// The observer that keeps the timeline of a battle.
#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub events: Vec<TimelineEvent>,
}

impl Observer for Timeline {
    const EVENTS: bool = true;

    fn start(&mut self, _slot0: &Pokemon, _slot1: &Pokemon) {
        self.events.clear();
    }

    fn event(&mut self, e: TimelineEvent) {
        self.events.push(e);
    }
}

/// The text of a move's stat changes ("+1 Attack<br>-1 Defense").
fn buff_string(buffs: [i32; 2]) -> String {
    let mut s = String::new();
    if buffs[0] != 0 {
        if buffs[0] > 0 {
            s.push('+');
        }
        s.push_str(&format!("{} Attack", buffs[0]));
        if buffs[1] != 0 {
            s.push_str("<br>");
        }
    }
    if buffs[1] > 0 {
        s.push('+');
    }
    if buffs[1] != 0 {
        s.push_str(&format!("{} Defense", buffs[1]));
    }
    s
}

/// The values of a move event: the damage, the energy change (+6 for a fast move of Aegislash Shield Form that
/// is not its own charge), the percent of the defender's max HP (one decimal), and the text of the stat changes
/// that applied.
pub(super) fn move_values(
    pk: &[Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
    damage: i32,
    buff: Option<BuffKind>,
) -> Vec<Value> {
    let mv = pk[a].mv(m);
    let mut energy = mv.energy_gain();
    if mv.energy() > 0 {
        energy = -mv.energy();
    }
    if pk[a].active_form_id == AEGISLASH_SHIELD
        && mv.energy_gain() > 0
        && !mv.id().contains("AEGISLASH_CHARGE")
    {
        energy = AEGISLASH_SHIELD_GAIN;
    }
    let percent = ((f64::from(damage) / f64::from(pk[d].stats.hp)) * 1000.0).round() / 10.0;
    let mut values = vec![
        Value::Int(damage),
        Value::Int(energy),
        Value::Float(percent),
    ];
    if buff.is_some() {
        values.push(Value::Text(buff_string(mv.buffs)));
    }
    values
}

/// The display time after a shield in a round of two charged moves with priority.
pub(super) fn shield_display_time(b: &Battle, display_time: &mut i32) {
    if b.use_priority && b.round_charged_move_used > 0 && b.round_shield_used {
        *display_time = b.time;
    }
}

/// The fields of a new event that its caller knows.
pub(super) struct NewEvent<'n> {
    pub kind: EventKind,
    pub name: &'n str,
    pub actor: usize,
    pub time: i32,
    pub values: Vec<Value>,
    pub editable: bool,
}

/// `pushEvent`: an event at the current turn (values [0] when there are none). The caller checks
/// `O::EVENTS` before it builds the values.
pub(super) fn push_event<O: Observer>(b: &Battle, pk: &[Pokemon], obs: &mut O, e: NewEvent) {
    let NewEvent {
        kind,
        name,
        actor,
        time,
        mut values,
        editable,
    } = e;
    if values.is_empty() {
        values.push(Value::Int(0));
    }
    let [slot0, slot1] = b.cell;
    obs.event(TimelineEvent {
        kind,
        name: name.to_string(),
        actor,
        time,
        turn: b.turns,
        values,
        editable,
        forms: [
            pk[slot0].species_name.to_string(),
            pk[slot1].species_name.to_string(),
        ],
    });
}
