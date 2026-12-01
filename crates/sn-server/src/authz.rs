//! Behörighet: rollkatalog och principal.
//!
//! Prototypen implementerar samma semantik som Cedar-policyerna i planen (bilaga C):
//! en roll på en enhet ger behörigheter på enheten och allt under den i trädet.

use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// En behörighet: en stabil nyckel i `snake_case`, t.ex. `members_read`.
///
/// Kärnans behörigheter är konstanter här ([`CORE_PERMISSIONS`]). En modul deklarerar sina egna i
/// manifestet ([`crate::modules::Manifest::permissions`]) med vilka roller som får dem som standard,
/// så att kärnan inte ändras när en modul läggs till. Modulens nycklar börjar med modulens id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Permission(&'static str);

impl Permission {
    /// En behörighet som en modul deklarerar. Nyckeln ska börja med modulens id.
    pub const fn new(key: &'static str) -> Self {
        Self(key)
    }

    pub const fn key(self) -> &'static str {
        self.0
    }

    pub const BODY_READ: Self = Self("body_read");
    pub const MEMBERS_READ: Self = Self("members_read");
    pub const MEMBERS_CONTACT_READ: Self = Self("members_contact_read");
    pub const PERSONAL_READ: Self = Self("personal_read");
    pub const NATIONAL_ID_READ: Self = Self("national_id_read");
    pub const MEMBERS_MANAGE: Self = Self("members_manage");
    pub const REPORTS_READ: Self = Self("reports_read");
    pub const AUDIT_READ: Self = Self("audit_read");
    /// Avgifter och betalstatus.
    pub const ECONOMY_READ: Self = Self("economy_read");
    /// Slå på och av moduler för enheten.
    pub const MODULES_MANAGE: Self = Self("modules_manage");
}

impl std::fmt::Display for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl Serialize for Permission {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

/// I `OpenAPI` är en behörighet en sträng med alla kända nycklar (kärnans och modulernas) som
/// tillåtna värden, så att genererade klienter får en typ med alla behörigheter.
impl utoipa::PartialSchema for Permission {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .enum_values(Some(catalog().map(|d| d.permission.0)))
            .description(Some("Behörighet. Kärnans och de inbyggda modulernas, se `GET /v1/permissions`."))
            .into()
    }
}

impl ToSchema for Permission {}

/// Beskrivning av en behörighet, för katalogen och för gränssnittet.
#[derive(Debug)]
pub struct PermissionDef {
    pub permission: Permission,
    pub label: &'static str,
    pub description: &'static str,
    /// Roller som får behörigheten som standard. För kärnans behörigheter anges rollerna i
    /// [`ROLE_DEFS`] och listan här är tom.
    pub default_roles: &'static [&'static str],
}

const fn core(permission: Permission, label: &'static str, description: &'static str) -> PermissionDef {
    PermissionDef { permission, label, description, default_roles: &[] }
}

/// Kärnans behörigheter.
pub static CORE_PERMISSIONS: &[PermissionDef] = &[
    core(Permission::BODY_READ, "Se enheten", "Se enheten, dess namn, underliggande enheter och antal medlemmar."),
    core(Permission::MEMBERS_READ, "Se medlemmar", "Se namn, medlemsnummer, ålder och placering."),
    core(
        Permission::MEMBERS_CONTACT_READ,
        "Se kontaktuppgifter",
        "E-post och telefon till medlemmar och vårdnadshavare.",
    ),
    core(Permission::PERSONAL_READ, "Se personuppgifter", "Adress, registerutdrag och uppföljningssamtal."),
    core(
        Permission::NATIONAL_ID_READ,
        "Visa personnummer (loggas)",
        "Hela personnumret. Kräver färsk inloggning och loggas.",
    ),
    core(
        Permission::MEMBERS_MANAGE,
        "Hantera medlemskap",
        "Ta in, flytta och avsluta medlemmar, och hantera kårens integrationer.",
    ),
    core(Permission::REPORTS_READ, "Rapporter", "Rapporter och statistik för enheten."),
    core(Permission::AUDIT_READ, "Revisionslogg", "Se vem som har läst och ändrat uppgifter."),
    core(Permission::ECONOMY_READ, "Se avgifter och betalningar", "Avgiftsgrupp, terminsavgifter och betalstatus."),
    core(Permission::MODULES_MANAGE, "Välja moduler", "Slå på och av moduler för enheten och allt under den."),
];

/// Alla behörigheter: kärnans och de inbyggda modulernas.
pub fn catalog() -> impl Iterator<Item = &'static PermissionDef> {
    CORE_PERMISSIONS.iter().chain(crate::modules::MODULES.iter().flat_map(|m| m.manifest().permissions.iter()))
}

pub fn permission_def(key: &str) -> Option<&'static PermissionDef> {
    catalog().find(|d| d.permission.0 == key)
}

#[derive(Debug)]
pub struct RoleDef {
    pub key: &'static str,
    pub label: &'static str,
    /// Kärnans behörigheter. Modulernas läggs till från modulernas manifest (se [`role_permissions`]).
    pub permissions: &'static [Permission],
}

const BODY_READ: Permission = Permission::BODY_READ;
const MEMBERS_READ: Permission = Permission::MEMBERS_READ;
const MEMBERS_CONTACT_READ: Permission = Permission::MEMBERS_CONTACT_READ;
const PERSONAL_READ: Permission = Permission::PERSONAL_READ;
const NATIONAL_ID_READ: Permission = Permission::NATIONAL_ID_READ;
const MEMBERS_MANAGE: Permission = Permission::MEMBERS_MANAGE;
const REPORTS_READ: Permission = Permission::REPORTS_READ;
const AUDIT_READ: Permission = Permission::AUDIT_READ;
const ECONOMY_READ: Permission = Permission::ECONOMY_READ;
const MODULES_MANAGE: Permission = Permission::MODULES_MANAGE;

pub const ROLE_DEFS: &[RoleDef] = &[
    RoleDef {
        key: "forbundsadmin",
        label: "Förbundsadministratör",
        permissions: &[
            BODY_READ,
            MEMBERS_READ,
            MEMBERS_CONTACT_READ,
            PERSONAL_READ,
            NATIONAL_ID_READ,
            MEMBERS_MANAGE,
            REPORTS_READ,
            AUDIT_READ,
            ECONOMY_READ,
            MODULES_MANAGE,
        ],
    },
    RoleDef {
        key: "distriktsordforande",
        label: "Distriktsordförande",
        permissions: &[BODY_READ, MEMBERS_READ, REPORTS_READ, MODULES_MANAGE],
    },
    RoleDef {
        key: "karordforande",
        label: "Kårordförande",
        permissions: &[
            BODY_READ,
            MEMBERS_READ,
            MEMBERS_CONTACT_READ,
            PERSONAL_READ,
            MEMBERS_MANAGE,
            REPORTS_READ,
            AUDIT_READ,
            ECONOMY_READ,
            MODULES_MANAGE,
        ],
    },
    RoleDef {
        key: "medlemsregistrerare",
        label: "Medlemsregistrerare",
        permissions: &[
            BODY_READ,
            MEMBERS_READ,
            MEMBERS_CONTACT_READ,
            PERSONAL_READ,
            NATIONAL_ID_READ,
            MEMBERS_MANAGE,
            REPORTS_READ,
            ECONOMY_READ,
        ],
    },
    RoleDef {
        key: "kassor",
        label: "Kårkassör",
        permissions: &[BODY_READ, MEMBERS_READ, MEMBERS_CONTACT_READ, REPORTS_READ, ECONOMY_READ],
    },
    RoleDef {
        key: "avdelningsledare",
        label: "Avdelningsledare",
        permissions: &[BODY_READ, MEMBERS_READ, MEMBERS_CONTACT_READ, PERSONAL_READ, REPORTS_READ],
    },
    RoleDef { key: "ledare", label: "Ledare", permissions: &[BODY_READ, MEMBERS_READ, MEMBERS_CONTACT_READ] },
    RoleDef { key: "assisterande_ledare", label: "Assisterande ledare", permissions: &[BODY_READ, MEMBERS_READ] },
    RoleDef { key: "patrulledare", label: "Patrulledare", permissions: &[BODY_READ, MEMBERS_READ] },
];

static ROLES: LazyLock<HashMap<&'static str, &'static RoleDef>> =
    LazyLock::new(|| ROLE_DEFS.iter().map(|r| (r.key, r)).collect());

/// Rollernas behörigheter: kärnans från [`ROLE_DEFS`] och modulernas från deras manifest.
static ROLE_PERMISSIONS: LazyLock<HashMap<&'static str, BTreeSet<Permission>>> = LazyLock::new(|| {
    let mut out: HashMap<&'static str, BTreeSet<Permission>> =
        ROLE_DEFS.iter().map(|r| (r.key, r.permissions.iter().copied().collect())).collect();
    for def in catalog() {
        for role in def.default_roles {
            if let Some(set) = out.get_mut(role) {
                set.insert(def.permission);
            }
        }
    }
    out
});

pub fn role(key: &str) -> Option<&'static RoleDef> {
    ROLES.get(key).copied()
}

pub fn role_label(key: &str) -> &str {
    role(key).map_or(key, |r| r.label)
}

/// Alla behörigheter som rollen ger, kärnans och modulernas.
pub fn role_permissions(key: &str) -> Option<&'static BTreeSet<Permission>> {
    ROLE_PERMISSIONS.get(key)
}

/// En rolltilldelning på en enhet i trädet.
#[derive(Debug, Clone)]
pub struct Grant {
    pub body_id: Uuid,
    pub body_path: String,
    pub body_name: String,
    pub body_kind: String,
    pub body_number: i32,
    pub role_key: String,
}

/// Den inloggade användaren med sina aktuella rolltilldelningar.
#[derive(Debug, Clone)]
pub struct Principal {
    pub account_id: Uuid,
    pub person_id: Uuid,
    pub member_no: i32,
    pub display_name: String,
    pub auth_level: String,
    pub auth_time: DateTime<Utc>,
    pub grants: Vec<Grant>,
}

/// Sant om `path` är `root` eller ligger under `root` i ltree-trädet.
pub fn is_within(path: &str, root: &str) -> bool {
    path == root || (path.starts_with(root) && path.as_bytes().get(root.len()) == Some(&b'.'))
}

impl Principal {
    fn grants_with(&self, perm: Permission) -> impl Iterator<Item = &Grant> {
        self.grants.iter().filter(move |g| role_permissions(&g.role_key).is_some_and(|r| r.contains(&perm)))
    }

    /// Minimala rötter (ltree-sökvägar) där behörigheten gäller.
    pub fn roots_for(&self, perm: Permission) -> Vec<String> {
        let mut paths: Vec<&str> = self.grants_with(perm).map(|g| g.body_path.as_str()).collect();
        paths.sort_unstable_by_key(|p| p.len());
        let mut roots: Vec<String> = Vec::new();
        for p in paths {
            if !roots.iter().any(|r| is_within(p, r)) {
                roots.push(p.to_owned());
            }
        }
        roots
    }

    pub fn can(&self, perm: Permission, path: &str) -> bool {
        self.grants_with(perm).any(|g| is_within(path, &g.body_path))
    }

    pub fn permissions_on(&self, path: &str) -> BTreeSet<Permission> {
        self.grants
            .iter()
            .filter(|g| is_within(path, &g.body_path))
            .filter_map(|g| role_permissions(&g.role_key))
            .flat_map(|r| r.iter().copied())
            .collect()
    }

    /// Step-up: känsliga åtgärder kräver färsk autentisering (max 15 min).
    /// I produktion kontrolleras även `acr` (MFA-nivå) från `ScoutID`.
    pub fn has_recent_auth(&self) -> bool {
        Utc::now().signed_duration_since(self.auth_time).num_minutes() < 15
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(grants: &[(&str, &str)]) -> Principal {
        Principal {
            account_id: Uuid::nil(),
            person_id: Uuid::nil(),
            member_no: 1,
            display_name: "Test".into(),
            auth_level: "dev".into(),
            auth_time: Utc::now(),
            grants: grants
                .iter()
                .map(|(path, role)| Grant {
                    body_id: Uuid::nil(),
                    body_path: (*path).into(),
                    body_name: String::new(),
                    body_kind: String::new(),
                    body_number: 0,
                    role_key: (*role).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn path_containment_respects_label_boundaries() {
        assert!(is_within("b1.b2.b3", "b1.b2"));
        assert!(is_within("b1.b2", "b1.b2"));
        assert!(!is_within("b1.b22", "b1.b2"));
        assert!(!is_within("b1", "b1.b2"));
    }

    #[test]
    fn leader_sees_only_own_troop() {
        let p = principal(&[("b1.b2.b3.b10", "avdelningsledare")]);
        assert!(p.can(Permission::MEMBERS_READ, "b1.b2.b3.b10.b11"));
        assert!(!p.can(Permission::MEMBERS_READ, "b1.b2.b3.b12"));
        assert!(!p.can(Permission::NATIONAL_ID_READ, "b1.b2.b3.b10"));
    }

    #[test]
    fn roots_are_minimal() {
        let p = principal(&[("b1.b2", "karordforande"), ("b1.b2.b5", "ledare"), ("b1.b9", "ledare")]);
        assert_eq!(p.roots_for(Permission::MEMBERS_READ), vec!["b1.b2".to_owned(), "b1.b9".to_owned()]);
        assert_eq!(p.roots_for(Permission::NATIONAL_ID_READ), [] as [std::string::String; 0]);
    }

    #[test]
    fn module_permissions_are_declared_correctly() {
        let mut keys: Vec<&str> = catalog().map(|d| d.permission.key()).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n, "varje behörighet finns en gång");
        for m in crate::modules::MODULES {
            let id = m.manifest().id;
            for d in m.manifest().permissions {
                assert!(d.permission.key().starts_with(&format!("{id}_")), "{} ska börja med {id}_", d.permission);
                for r in d.default_roles {
                    assert!(role(r).is_some(), "okänd roll {r} för {}", d.permission);
                }
            }
        }
    }

    #[test]
    fn roles_get_module_permissions() {
        let leader = role_permissions("ledare").expect("rollen finns");
        assert!(leader.contains(&Permission::new("attendance_write")), "från Närvaros manifest");
        assert!(!role_permissions("kassor").expect("rollen finns").contains(&Permission::new("attendance_read")));
    }
}
