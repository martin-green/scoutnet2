//! Reglerna för statsbidraget (docs/moduler/statsbidrag.md, avsnitt 4) som data per bidragsår,
//! och kontrollen per medlemsförening. Rena funktioner utan databas.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Årets regler och belopp. Beloppen i prototypen är påhittade.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Rules {
    pub min_age: i32,
    pub max_age: i32,
    pub min_members: usize,
    /// Andel av medlemmarna som ska vara inom åldersspannet, i procent.
    pub min_share_pct: u32,
    /// Bidrag per medlem i åldersspannet (öre), förra årets belopp.
    pub per_member_ore: i64,
    /// Bidrag per godkänd medlemsförening (öre), förra årets belopp.
    pub per_association_ore: i64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            min_age: 6,
            max_age: 25,
            min_members: 5,
            min_share_pct: 60,
            per_member_ore: 14_000,
            per_association_ore: 190_000,
        }
    }
}

/// En medlem som räknas i en medlemsförening.
#[derive(Debug, Clone)]
pub struct Member {
    pub person_id: Uuid,
    pub birth_year: i32,
    pub confirmed: bool,
}

/// Resultatet för en medlemsförening.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Check {
    pub members: usize,
    /// Medlemmar i åldersspannet under bidragsåret.
    pub in_age: usize,
    pub share_pct: u32,
    /// Medlemmar med bekräftat medlemskap (betald avgift eller bekräftad avgiftsbefriad).
    pub confirmed: usize,
    pub ok: bool,
    /// Förklaringar till det som inte uppfyller reglerna.
    pub problems: Vec<String>,
    /// Uppskattat bidrag om föreningen godkänns (öre).
    pub estimate_ore: i64,
}

/// Kontrollerar en medlemsförening för bidragsåret `year` (åldern räknas som `year` − födelseår).
pub fn check(rules: &Rules, year: i32, members: &[Member]) -> Check {
    let in_age = members.iter().filter(|m| (rules.min_age..=rules.max_age).contains(&(year - m.birth_year))).count();
    let share_pct = if members.is_empty() { 0 } else { u32::try_from(in_age * 100 / members.len()).unwrap_or(0) };
    let confirmed = members.iter().filter(|m| m.confirmed).count();
    let mut problems = Vec::new();
    if members.len() < rules.min_members {
        problems.push(format!("{} medlemmar, behöver minst {}", members.len(), rules.min_members));
    }
    if share_pct < rules.min_share_pct {
        problems.push(format!(
            "{share_pct} % är {}–{} år, behöver minst {} %",
            rules.min_age, rules.max_age, rules.min_share_pct
        ));
    }
    let ok = problems.is_empty();
    let estimate_ore =
        if ok { rules.per_association_ore + rules.per_member_ore * i64::try_from(in_age).unwrap_or(0) } else { 0 };
    Check { members: members.len(), in_age, share_pct, confirmed, ok, problems, estimate_ore }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn members(years: &[i32]) -> Vec<Member> {
        years.iter().map(|&y| Member { person_id: Uuid::nil(), birth_year: y, confirmed: true }).collect()
    }

    #[test]
    fn small_patrol_fails_with_explanation() {
        let c = check(&Rules::default(), 2026, &members(&[2014, 2014, 2015, 2015]));
        assert!(!c.ok);
        assert_eq!(c.problems, vec!["4 medlemmar, behöver minst 5"]);
        assert_eq!(c.estimate_ore, 0);
    }

    #[test]
    fn age_share_and_estimate() {
        let r = Rules::default();
        // 5 barn och 2 vuxna: 71 % i åldern 6–25.
        let ok = check(&r, 2026, &members(&[2014, 2014, 2015, 2015, 2016, 1980, 1975]));
        assert!(ok.ok, "{:?}", ok.problems);
        assert_eq!((ok.in_age, ok.share_pct), (5, 71));
        assert_eq!(ok.estimate_ore, r.per_association_ore + 5 * r.per_member_ore);
        // 5 barn och 4 vuxna: 55 %.
        let low = check(&r, 2026, &members(&[2014, 2014, 2015, 2015, 2016, 1980, 1975, 1970, 1990]));
        assert!(!low.ok);
        assert!(low.problems[0].starts_with("55 %"));
    }

    #[test]
    fn age_is_counted_for_the_grant_year() {
        // Född 2001 är 25 år 2026 och räknas, men inte 2027.
        assert_eq!(check(&Rules::default(), 2026, &members(&[2001])).in_age, 1);
        assert_eq!(check(&Rules::default(), 2027, &members(&[2001])).in_age, 0);
    }
}
