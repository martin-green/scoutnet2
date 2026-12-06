//! Listor och mottagare (docs/moduler/epostlistor.md, avsnitt 4 och 5).
//!
//! Standardlistorna räknas fram när de används, så de följer avdelningar, placeringar och
//! vårdnadshavare utan synk. Egna listor är ett urval i medlemslistans filterspråk och en målgrupp,
//! och räknas fram med kärnans [`matching_people`] med den inloggades behörighet.

use std::collections::HashMap;

use axum::{extract::Query, http::Uri};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    AppState,
    authz::Principal,
    error::{ApiError, ApiResult},
    routes::members::{MemberQuery, matching_people},
};

/// Domänen för listadresser. Kåren får en underdomän, t.ex. `bjorkdalen.lists.scouterna.se`.
pub const DOMAIN: &str = "lists.scouterna.se";
/// Högst så många personer i en egen lista.
const MAX_CUSTOM: i64 = 2000;

/// Kortnamn i adresser: gemener utan å, ä och ö. "Björkdalens scoutkår" blir `bjorkdalen`.
/// I målbilden är kortnamnet ett eget fält i kärnan, unikt i landet (avsnitt 7.1).
pub fn slug(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut base = lower.trim();
    for suffix in [" scoutkår", " scoutdistrikt", " sjöscoutkår"] {
        if let Some(b) = base.strip_suffix(suffix) {
            base = b.strip_suffix('s').unwrap_or(b);
        }
    }
    let mut out = String::new();
    for c in base.chars() {
        match c {
            'å' | 'ä' | 'à' | 'á' => out.push('a'),
            'ö' | 'ø' | 'ó' => out.push('o'),
            'é' | 'è' => out.push('e'),
            'ü' => out.push('u'),
            c if c.is_ascii_alphanumeric() => out.push(c),
            _ if !out.ends_with('-') && !out.is_empty() => out.push('-'),
            _ => {}
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// En lista som går att skicka till.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ListDef {
    /// Stabil nyckel, t.ex. `troop:<id>:guardians` eller `custom:<id>`.
    pub key: String,
    pub name: String,
    /// Adressen som går att komma ihåg, t.ex. `sparhundarna-vardnadshavare@bjorkdalen.lists.scouterna.se`.
    pub address: String,
    /// `member` (medlemmen), `guardians` (vårdnadshavare) eller `both`.
    pub audience: String,
    /// `standard` eller `custom`.
    pub kind: String,
    pub description: String,
    pub owner_id: Uuid,
    pub owner_name: String,
    #[serde(skip)]
    pub owner_path: String,
    #[serde(skip)]
    pub query: Option<String>,
}

/// En mottagare med skäl.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Recipient {
    /// Medlemmen, när mottagaren är medlemmen själv.
    pub person_id: Option<Uuid>,
    /// Vårdnadshavaren som person, om hen finns i registret.
    pub guardian_person_id: Option<Uuid>,
    /// Barnet, när mottagaren är vårdnadshavare.
    pub child_id: Option<Uuid>,
    pub name: String,
    pub email: Option<String>,
    /// Varför personen får utskicket, t.ex. "Vårdnadshavare till Juni Björk (Spårhundarna)".
    pub reasons: Vec<String>,
    #[serde(skip)]
    pub first_name: String,
    #[serde(skip)]
    pub child_name: String,
    #[serde(skip)]
    pub troop: String,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    person_id: Option<Uuid>,
    guardian_person_id: Option<Uuid>,
    child_id: Option<Uuid>,
    name: String,
    email: Option<String>,
    reason: String,
    child_name: Option<String>,
    troop: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct Unit {
    id: Uuid,
    kind: String,
    name: String,
    path: String,
    group_name: Option<String>,
}

async fn unit(db: &sqlx::PgPool, id: Uuid) -> sqlx::Result<Unit> {
    sqlx::query_as(
        "SELECT b.id, b.kind, b.name, b.path::text AS path,
                (SELECT g.name FROM body g WHERE g.kind = 'group' AND b.path <@ g.path LIMIT 1) AS group_name
         FROM body b WHERE b.id = $1",
    )
    .bind(id)
    .fetch_one(db)
    .await
}

fn std_list(u: &Unit, what: &str, name: &str, local: &str, audience: &str, description: &str) -> ListDef {
    let domain = format!("{}.{DOMAIN}", slug(u.group_name.as_deref().unwrap_or(&u.name)));
    ListDef {
        key: format!("{}:{}:{what}", u.kind, u.id),
        name: name.into(),
        address: format!("{local}@{domain}"),
        audience: audience.into(),
        kind: "standard".into(),
        description: description.into(),
        owner_id: u.id,
        owner_name: u.name.clone(),
        owner_path: u.path.clone(),
        query: None,
    }
}

fn troop_lists(u: &Unit) -> Vec<ListDef> {
    let s = slug(&u.name);
    vec![
        std_list(
            u,
            "guardians",
            &format!("{} – vårdnadshavare", u.name),
            &format!("{s}-vardnadshavare"),
            "guardians",
            "Vårdnadshavare till avdelningens scouter.",
        ),
        std_list(
            u,
            "scouts",
            &format!("{} – scouter", u.name),
            &format!("{s}-scouter"),
            "member",
            "Avdelningens scouter som är 13 år eller äldre och har egen e-post.",
        ),
        std_list(
            u,
            "leaders",
            &format!("{} – ledare", u.name),
            &format!("{s}-ledare"),
            "member",
            "Avdelningens ledare.",
        ),
    ]
}

fn group_lists(u: &Unit) -> Vec<ListDef> {
    vec![
        std_list(
            u,
            "leaders",
            "Alla ledare",
            "ledare",
            "member",
            "Alla med ledarplacering eller funktionärsroll i kåren.",
        ),
        std_list(
            u,
            "guardians",
            "Alla vårdnadshavare",
            "vardnadshavare",
            "guardians",
            "Vårdnadshavare till kårens aktiva scouter under 18 år.",
        ),
        std_list(
            u,
            "waiting",
            "Väntelistan",
            "vantelistan",
            "both",
            "Personer i väntelistan, eller deras vårdnadshavare om de är under 18 år.",
        ),
    ]
}

#[derive(Debug, sqlx::FromRow)]
struct CustomRow {
    id: Uuid,
    name: String,
    query: String,
    audience: String,
    body_id: Uuid,
}

fn custom_list(u: &Unit, c: CustomRow) -> ListDef {
    let domain = format!("{}.{DOMAIN}", slug(u.group_name.as_deref().unwrap_or(&u.name)));
    ListDef {
        key: format!("custom:{}", c.id),
        address: format!("{}@{domain}", slug(&c.name)),
        name: c.name,
        audience: c.audience,
        kind: "custom".into(),
        description: "Egen lista från ett urval i medlemslistan.".into(),
        owner_id: u.id,
        owner_name: u.name.clone(),
        owner_path: u.path.clone(),
        query: Some(c.query),
    }
}

/// Listor för en enhet. För en kår även avdelningarnas listor. Egna listor för enheten och dess avdelningar.
pub async fn lists_for(db: &sqlx::PgPool, body_id: Uuid) -> ApiResult<Vec<ListDef>> {
    let u = unit(db, body_id).await?;
    let mut out = match u.kind.as_str() {
        "troop" => troop_lists(&u),
        "group" => group_lists(&u),
        _ => return Err(ApiError::BadRequest("e-postlistor finns för kårer och avdelningar".into())),
    };
    let mut units = vec![u];
    if units[0].kind == "group" {
        let troops: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM body WHERE kind = 'troop' AND status = 'active' AND path <@ $1::ltree ORDER BY name",
        )
        .bind(&units[0].path)
        .fetch_all(db)
        .await?;
        for t in troops {
            let tu = unit(db, t).await?;
            out.extend(troop_lists(&tu));
            units.push(tu);
        }
    }
    let ids: Vec<Uuid> = units.iter().map(|u| u.id).collect();
    let custom: Vec<CustomRow> = sqlx::query_as(
        "SELECT id, name, query, audience, body_id FROM mail_list WHERE body_id = ANY($1) AND archived_at IS NULL ORDER BY name",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    for c in custom {
        if let Some(u) = units.iter().find(|u| u.id == c.body_id) {
            out.push(custom_list(u, c));
        }
    }
    Ok(out)
}

/// Tolkar ett urval i medlemslistans filterspråk (`status=active&troop_type=sparare`).
pub fn parse_query(query: &str) -> ApiResult<MemberQuery> {
    let uri: Uri = format!("/?{query}").parse().map_err(|_| ApiError::BadRequest("ogiltigt urval".into()))?;
    let Query(q) =
        Query::<MemberQuery>::try_from_uri(&uri).map_err(|e| ApiError::BadRequest(format!("ogiltigt urval: {e}")))?;
    Ok(q)
}

const GUARDIAN_SELECT: &str =
    "SELECT g.account_person_id AS guardian_person_id, NULL::uuid AS person_id, p.id AS child_id,
        g.name, g.email, p.first_name || ' ' || p.last_name AS child_name, t.name AS troop,
        'Vårdnadshavare till ' || p.first_name || ' ' || p.last_name || coalesce(' (' || t.name || ')', '') AS reason";

/// Mottagarna i en lista. Mottagare utan e-post tas med, så att de kan visas som varning.
#[expect(clippy::too_many_lines, reason = "en fråga per listtyp, tydligast i ett stycke")]
pub async fn resolve(state: &AppState, principal: &Principal, list: &ListDef) -> ApiResult<Vec<Recipient>> {
    let db = &state.db;
    let mut parts = list.key.split(':');
    let (kind, id, what) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let id: Uuid = id.parse().map_err(|_| ApiError::NotFound)?;
    let placed = "FROM placement pl JOIN body b ON b.id = pl.body_id JOIN person p ON p.id = pl.person_id
         LEFT JOIN body t ON t.kind = 'troop' AND b.path <@ t.path
         WHERE b.path <@ $1::ltree AND pl.valid @> current_date";
    let rows: Vec<Row> = match (kind, what) {
        ("troop", "guardians") => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "{GUARDIAN_SELECT} FROM placement pl JOIN body b ON b.id = pl.body_id JOIN person p ON p.id = pl.person_id
                 LEFT JOIN body t ON t.kind = 'troop' AND b.path <@ t.path JOIN guardian g ON g.child_id = p.id
                 WHERE b.path <@ $1::ltree AND pl.valid @> current_date AND NOT pl.is_leader ORDER BY p.last_name, g.name"
            )))
            .bind(&list.owner_path)
            .fetch_all(db)
            .await?
        }
        ("troop", "scouts" | "leaders") => {
            let (leader, extra, role) = if what == "leaders" {
                ("pl.is_leader", "", "Ledare i ")
            } else {
                ("NOT pl.is_leader", "AND p.birth_date <= current_date - interval '13 years'", "Scout i ")
            };
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT DISTINCT p.id AS person_id, NULL::uuid AS guardian_person_id, NULL::uuid AS child_id,
                        p.first_name || ' ' || p.last_name AS name, p.email, NULL AS child_name, t.name AS troop,
                        '{role}' || coalesce(t.name, '') AS reason
                 {placed} AND {leader} {extra}"
            )))
            .bind(&list.owner_path)
            .fetch_all(db)
            .await?
        }
        ("group", "leaders") => {
            sqlx::query_as(
                "SELECT DISTINCT ON (p.id) p.id AS person_id, NULL::uuid AS guardian_person_id, NULL::uuid AS child_id,
                        p.first_name || ' ' || p.last_name AS name, p.email, NULL AS child_name, x.unit AS troop,
                        x.why || ' ' || x.unit AS reason
                 FROM (SELECT pl.person_id, 'Ledare i' AS why, b.name AS unit, 1 AS o
                       FROM placement pl JOIN body b ON b.id = pl.body_id
                       WHERE b.path <@ $1::ltree AND pl.valid @> current_date AND pl.is_leader
                       UNION ALL
                       SELECT ra.person_id, 'Roll:' AS why, ra.role_key || ' i ' || b.name, 2
                       FROM role_assignment ra JOIN body b ON b.id = ra.body_id
                       WHERE b.path <@ $1::ltree AND ra.valid @> current_date) x
                 JOIN person p ON p.id = x.person_id ORDER BY p.id, x.o",
            )
            .bind(&list.owner_path)
            .fetch_all(db)
            .await?
        }
        ("group", "guardians") => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "{GUARDIAN_SELECT} FROM member_current mc JOIN person p ON p.id = mc.id JOIN guardian g ON g.child_id = p.id
                 LEFT JOIN body t ON t.id = mc.troop_id
                 WHERE mc.group_id = $1 AND mc.membership_status = 'active' AND NOT mc.is_leader
                   AND p.birth_date > current_date - interval '18 years'
                 ORDER BY p.last_name, g.name"
            )))
            .bind(id)
            .fetch_all(db)
            .await?
        }
        ("group", "waiting") => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "{GUARDIAN_SELECT} FROM member_current mc JOIN person p ON p.id = mc.id JOIN guardian g ON g.child_id = p.id
                 LEFT JOIN body t ON t.id = mc.troop_id
                 WHERE mc.group_id = $1 AND mc.membership_status = 'waiting' AND p.birth_date > current_date - interval '18 years'
                 UNION ALL
                 SELECT p.id, NULL::uuid, NULL::uuid, p.first_name || ' ' || p.last_name, p.email, NULL, NULL, 'I väntelistan'
                 FROM member_current mc JOIN person p ON p.id = mc.id
                 WHERE mc.group_id = $1 AND mc.membership_status = 'waiting' AND p.birth_date <= current_date - interval '18 years'"
            )))
            .bind(id)
            .fetch_all(db)
            .await?
        }
        ("custom", _) => {
            let q = parse_query(list.query.as_deref().unwrap_or(""))?;
            let ids = matching_people(state, principal, &list.owner_path, &q, MAX_CUSTOM).await?;
            let mut rows: Vec<Row> = Vec::new();
            if list.audience != "guardians" {
                rows.extend(
                    sqlx::query_as::<_, Row>(
                        "SELECT p.id AS person_id, NULL::uuid AS guardian_person_id, NULL::uuid AS child_id,
                                p.first_name || ' ' || p.last_name AS name, p.email, NULL AS child_name, mc.troop_name AS troop,
                                'Med i urvalet' || coalesce(' (' || mc.troop_name || ')', '') AS reason
                         FROM person p JOIN member_current mc ON mc.id = p.id WHERE p.id = ANY($1)",
                    )
                    .bind(&ids)
                    .fetch_all(db)
                    .await?,
                );
            }
            if list.audience != "member" {
                rows.extend(
                    sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(format!(
                        "{GUARDIAN_SELECT} FROM person p JOIN guardian g ON g.child_id = p.id
                         LEFT JOIN member_current mc ON mc.id = p.id LEFT JOIN body t ON t.id = mc.troop_id
                         WHERE p.id = ANY($1)"
                    )))
                    .bind(&ids)
                    .fetch_all(db)
                    .await?,
                );
            }
            rows
        }
        _ => return Err(ApiError::NotFound),
    };
    Ok(rows.into_iter().map(to_recipient).collect())
}

fn to_recipient(r: Row) -> Recipient {
    Recipient {
        first_name: r.name.split_whitespace().next().unwrap_or_default().to_owned(),
        person_id: r.person_id,
        guardian_person_id: r.guardian_person_id,
        child_id: r.child_id,
        name: r.name,
        email: r.email.map(|e| e.trim().to_owned()).filter(|e| e.contains('@')),
        reasons: vec![r.reason],
        child_name: r.child_name.unwrap_or_default(),
        troop: r.troop.unwrap_or_default(),
    }
}

/// Mottagare från flera listor. Den som finns i flera listor (eller är vårdnadshavare till flera
/// scouter) får ett meddelande, med alla skäl.
pub fn merge(all: Vec<Recipient>) -> Vec<Recipient> {
    let mut out: Vec<Recipient> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in all {
        let key = match (&r.email, r.person_id, r.guardian_person_id) {
            (Some(e), ..) => e.to_lowercase(),
            (None, Some(p), _) | (None, None, Some(p)) => p.to_string(),
            (None, None, None) => format!("{}:{}", r.name, r.child_id.unwrap_or_default()),
        };
        if let Some(&i) = index.get(&key) {
            let existing = &mut out[i];
            for reason in r.reasons {
                if !existing.reasons.contains(&reason) {
                    existing.reasons.push(reason);
                }
            }
            if !existing.child_name.is_empty()
                && !r.child_name.is_empty()
                && !existing.child_name.contains(&r.child_name)
            {
                existing.child_name = format!("{} och {}", existing.child_name, r.child_name);
            }
        } else {
            index.insert(key, out.len());
            out.push(r);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Björkdalens scoutkår"), "bjorkdalen");
        assert_eq!(slug("Spårhundarna"), "sparhundarna");
        assert_eq!(slug("Ledare och vuxna"), "ledare-och-vuxna");
        assert_eq!(slug("Älvstadens scoutdistrikt"), "alvstaden");
    }

    fn r(email: Option<&str>, reason: &str, child: &str) -> Recipient {
        Recipient {
            person_id: None,
            guardian_person_id: None,
            child_id: None,
            name: "Karin".into(),
            email: email.map(Into::into),
            reasons: vec![reason.into()],
            first_name: "Karin".into(),
            child_name: child.into(),
            troop: String::new(),
        }
    }

    #[test]
    fn one_message_per_address_with_all_reasons() {
        let merged = merge(vec![
            r(Some("karin@example.org"), "Vårdnadshavare till Juni", "Juni"),
            r(Some("Karin@Example.org"), "Vårdnadshavare till Ture", "Ture"),
            r(None, "Ledare", ""),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].reasons.len(), 2);
        assert_eq!(merged[0].child_name, "Juni och Ture");
    }
}
