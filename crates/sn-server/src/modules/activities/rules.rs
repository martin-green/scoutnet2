//! Avbokningsregler och målgrupp som data (docs/moduler/aktiviteter.md, avsnitt 2).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Från `from` tas `fee_pct` procent av avgiften ut vid avanmälan.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CancelRule {
    pub from: NaiveDate,
    pub fee_pct: u32,
}

/// Avgiften vid avanmälan en viss dag: den högsta andelen bland reglerna som har börjat gälla.
pub fn cancel_fee(rules: &[CancelRule], fee_ore: i32, today: NaiveDate) -> i32 {
    let pct = rules.iter().filter(|r| r.from <= today).map(|r| r.fee_pct.min(100)).max().unwrap_or(0);
    i32::try_from(i64::from(fee_ore) * i64::from(pct) / 100).unwrap_or(fee_ore)
}

/// Reglerna som text, t.ex. "Från 5 december: 50 % av avgiften".
pub fn describe(rules: &[CancelRule]) -> Vec<String> {
    const MONTHS: [&str; 12] = [
        "januari",
        "februari",
        "mars",
        "april",
        "maj",
        "juni",
        "juli",
        "augusti",
        "september",
        "oktober",
        "november",
        "december",
    ];
    let mut sorted = rules.to_vec();
    sorted.sort_by_key(|r| r.from);
    sorted
        .iter()
        .map(|r| {
            use chrono::Datelike;
            let month = MONTHS.get(r.from.month0() as usize).copied().unwrap_or("");
            format!("Från {} {month}: {} % av avgiften", r.from.day(), r.fee_pct.min(100))
        })
        .collect()
}

/// Målgruppen för ett arrangemang. Tomma listor och saknade åldrar: alla.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub troop_types: Vec<String>,
    pub roles: Vec<String>,
    pub min_age: Option<i32>,
    pub max_age: Option<i32>,
}

/// Det som avgör om ett arrangemang riktar sig till en person.
#[derive(Debug, Clone)]
pub struct Who {
    pub troop_type: Option<String>,
    pub age: i32,
    pub roles: Vec<String>,
}

pub fn matches(t: &Target, w: &Who) -> bool {
    let branch = t.troop_types.is_empty() || w.troop_type.as_ref().is_some_and(|tt| t.troop_types.contains(tt));
    let role = t.roles.is_empty() || w.roles.iter().any(|r| t.roles.contains(r));
    let age = t.min_age.is_none_or(|a| w.age >= a) && t.max_age.is_none_or(|a| w.age <= a);
    // En kurs för roller riktar sig till den som har rollen, oavsett gren.
    if t.roles.is_empty() { branch && age } else { role && age }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).expect("datum")
    }

    #[test]
    fn cancellation_fee_follows_the_dates() {
        let rules = [CancelRule { from: d(12, 5), fee_pct: 50 }, CancelRule { from: d(12, 15), fee_pct: 100 }];
        assert_eq!(cancel_fee(&rules, 60_000, d(12, 1)), 0);
        assert_eq!(cancel_fee(&rules, 60_000, d(12, 5)), 30_000);
        assert_eq!(cancel_fee(&rules, 60_000, d(12, 20)), 60_000);
        assert_eq!(describe(&rules), vec!["Från 5 december: 50 % av avgiften", "Från 15 december: 100 % av avgiften"]);
    }

    #[test]
    fn target_groups() {
        let scout = Who { troop_type: Some("aventyrare".into()), age: 13, roles: vec![] };
        let leader = Who { troop_type: None, age: 34, roles: vec!["avdelningsledare".into()] };
        let hike = Target { troop_types: vec!["aventyrare".into(), "utmanare".into()], ..Target::default() };
        let course = Target { roles: vec!["avdelningsledare".into(), "ledare".into()], ..Target::default() };
        let party = Target::default();
        assert!(matches(&hike, &scout) && !matches(&hike, &leader));
        assert!(matches(&course, &leader) && !matches(&course, &scout));
        assert!(matches(&party, &scout) && matches(&party, &leader));
        assert!(!matches(&Target { max_age: Some(12), ..Target::default() }, &scout));
    }
}
