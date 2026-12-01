//! Kartan och spelreglerna (docs/moduler/marken.md, avsnitt 4). Rena funktioner utan databas,
//! så att reglerna kan testas och ändras på ett ställe.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// En karta med märken, steg och vägar.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProgramMap {
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub description: String,
    /// Grenar som använder kartan, t.ex. `aventyrare`.
    pub troop_types: Vec<String>,
    pub width: i32,
    pub height: i32,
    /// Bakgrunden som SVG. Ska visas som bild (`<image>`), aldrig infogas i sidan.
    pub background_svg: String,
    pub badges: Vec<Badge>,
    pub steps: Vec<Step>,
    pub paths: Vec<PathDto>,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Badge {
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub description: String,
    pub color: String,
    /// Antal klara steg som krävs för märket.
    pub required: i32,
    /// Antal steg i märket.
    pub step_count: i32,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Step {
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub description: String,
    pub badge_id: Option<Uuid>,
    pub x: i32,
    pub y: i32,
    /// `attendance` (närvaro räcker) eller `leader` (ledaren godkänner).
    pub completion: String,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct PathDto {
    pub from: Uuid,
    pub to: Uuid,
}

/// Ett märkes läge för en scout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct BadgeState {
    pub badge_id: Uuid,
    pub done: i32,
    pub required: i32,
    pub earned: bool,
}

impl ProgramMap {
    pub fn has_step(&self, id: Uuid) -> bool {
        self.steps.iter().any(|s| s.id == id)
    }

    pub fn step(&self, id: Uuid) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// Öppna steg: inte klara, och antingen startsteg (ingen väg in) eller med en väg från ett klart steg.
    pub fn open_steps(&self, done: &HashSet<Uuid>) -> Vec<Uuid> {
        let mut incoming: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for p in &self.paths {
            incoming.entry(p.to).or_default().push(p.from);
        }
        self.steps
            .iter()
            .filter(|s| !done.contains(&s.id))
            .filter(|s| incoming.get(&s.id).is_none_or(|from| from.iter().any(|f| done.contains(f))))
            .map(|s| s.id)
            .collect()
    }

    /// Märkenas läge: antal klara steg mot kravet.
    pub fn badge_states(&self, done: &HashSet<Uuid>) -> Vec<BadgeState> {
        self.badges
            .iter()
            .map(|b| {
                let n = self.steps.iter().filter(|s| s.badge_id == Some(b.id) && done.contains(&s.id)).count();
                let n = i32::try_from(n).unwrap_or(i32::MAX);
                BadgeState { badge_id: b.id, done: n, required: b.required, earned: n >= b.required }
            })
            .collect()
    }
}

/// Pjäsen står på det senast avklarade steget. `done` är klara steg i tidsordning.
pub fn piece(done_in_order: &[Uuid]) -> Option<Uuid> {
    done_in_order.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn step(n: u128, badge: Option<u128>) -> Step {
        Step {
            id: id(n),
            key: format!("s{n}"),
            name: String::new(),
            description: String::new(),
            badge_id: badge.map(id),
            x: 0,
            y: 0,
            completion: "attendance".into(),
        }
    }

    /// 1 → 2 → 4, 1 → 3 → 4, och 5 är ett eget startsteg. Märke 100: steg 1–3, kräver 2.
    fn map() -> ProgramMap {
        ProgramMap {
            id: id(0),
            key: "test".into(),
            name: "Test".into(),
            description: String::new(),
            troop_types: vec![],
            width: 100,
            height: 100,
            background_svg: String::new(),
            badges: vec![Badge {
                id: id(100),
                key: "b".into(),
                name: "B".into(),
                description: String::new(),
                color: "#000000".into(),
                required: 2,
                step_count: 3,
            }],
            steps: vec![step(1, Some(100)), step(2, Some(100)), step(3, Some(100)), step(4, None), step(5, None)],
            paths: [(1, 2), (1, 3), (2, 4), (3, 4)].iter().map(|&(f, t)| PathDto { from: id(f), to: id(t) }).collect(),
        }
    }

    #[test]
    fn start_steps_are_open_from_the_beginning() {
        assert_eq!(map().open_steps(&HashSet::new()), vec![id(1), id(5)]);
    }

    #[test]
    fn a_step_opens_when_any_step_before_it_is_done() {
        let m = map();
        let done: HashSet<Uuid> = [id(1)].into();
        assert_eq!(m.open_steps(&done), vec![id(2), id(3), id(5)]);
        let done: HashSet<Uuid> = [id(1), id(3)].into();
        assert_eq!(m.open_steps(&done), vec![id(2), id(4), id(5)], "4 öppnas via 3, utan att 2 är klart");
    }

    #[test]
    fn badge_is_earned_at_the_required_count() {
        let m = map();
        let one: HashSet<Uuid> = [id(1)].into();
        assert_eq!(m.badge_states(&one)[0], BadgeState { badge_id: id(100), done: 1, required: 2, earned: false });
        let two: HashSet<Uuid> = [id(1), id(3), id(4)].into();
        assert!(m.badge_states(&two)[0].earned, "2 av 3 räcker, steg 4 hör inte till märket");
    }

    #[test]
    fn piece_stands_on_latest_done_step() {
        assert_eq!(piece(&[]), None);
        assert_eq!(piece(&[id(1), id(3)]), Some(id(3)));
    }
}
