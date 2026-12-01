//! Exempelkartor för prototypen. De är påhittade och är inte Scouternas program: riktiga kartor
//! och märken läggs in av förbundet som data (docs/moduler/marken.md, etapp 1).

use sqlx::PgConnection;
use uuid::Uuid;

struct DemoMap {
    key: &'static str,
    name: &'static str,
    description: &'static str,
    troop_types: &'static [&'static str],
    svg: &'static str,
    badges: &'static [DemoBadge],
    steps: &'static [DemoStep],
    paths: &'static [(&'static str, &'static str)],
    /// Ordningen som avdelningarnas möten genomför stegen i demodatan.
    sequence: &'static [&'static str],
}

struct DemoBadge {
    key: &'static str,
    name: &'static str,
    description: &'static str,
    color: &'static str,
    required: Option<i32>,
}

struct DemoStep {
    key: &'static str,
    name: &'static str,
    description: &'static str,
    badge: &'static str,
    x: i32,
    y: i32,
    /// Ledaren godkänner (annars räcker närvaro).
    leader: bool,
}

const fn step(
    key: &'static str,
    name: &'static str,
    badge: &'static str,
    x: i32,
    y: i32,
    leader: bool,
    description: &'static str,
) -> DemoStep {
    DemoStep { key, name, description, badge, x, y, leader }
}

static MAPS: &[DemoMap] = &[
    DemoMap {
        key: "exempel-aventyrson",
        name: "Äventyrsön (exempel)",
        description: "Exempelkarta i prototypen, inte Scouternas program. Från hamnen kan patrullen ta olika vägar mot fyren och toppen.",
        troop_types: &["aventyrare", "utmanare"],
        svg: ISLAND_SVG,
        badges: &[
            DemoBadge {
                key: "lagerliv",
                name: "Lägerliv",
                description: "Klara dig ute: packa, laga mat, tälta och första hjälpen.",
                color: "#2e7d32",
                required: Some(4),
            },
            DemoBadge {
                key: "navigator",
                name: "Navigatör",
                description: "Hitta rätt med karta och kompass, även i mörker.",
                color: "#1565c0",
                required: None,
            },
            DemoBadge {
                key: "ledarskap",
                name: "Ledarskap",
                description: "Led andra: lekar, patrullråd och en egen hajk.",
                color: "#e65100",
                required: Some(3),
            },
        ],
        steps: &[
            step(
                "a01",
                "Hamnen: packa ryggsäcken",
                "lagerliv",
                140,
                520,
                false,
                "Packa för en dag ute efter väder och plan.",
            ),
            step(
                "a02",
                "Laga mat på stormkök",
                "lagerliv",
                280,
                440,
                true,
                "Laga en måltid till patrullen, säkert och utan att något bränns.",
            ),
            step("a03", "Sätt upp tältet", "lagerliv", 270, 545, false, "Välj plats och sätt upp tältet tillsammans."),
            step("a04", "Övernatta ute", "lagerliv", 430, 500, true, "Sov ute en natt med patrullen."),
            step("a05", "Kartans tecken", "navigator", 340, 330, false, "Lär dig kartans tecken och färger."),
            step("a06", "Kompassgång", "navigator", 490, 260, true, "Gå en bana med kompass och stegräkning."),
            step("a07", "Orientera i mörker", "navigator", 650, 215, true, "Hitta fram med karta och pannlampa."),
            step(
                "a08",
                "Fyren: planera en hajk",
                "ledarskap",
                815,
                175,
                true,
                "Gör en plan med rutt, mat och packlista.",
            ),
            step("a09", "Led en lek", "ledarskap", 610, 430, false, "Förklara och led en lek för avdelningen."),
            step("a10", "Patrullens råd", "ledarskap", 760, 390, false, "Håll i patrullens råd och för protokoll."),
            step("a11", "Första hjälpen", "lagerliv", 560, 540, true, "Ta hand om skavsår, brännskada och stukning."),
            step(
                "a12",
                "Toppen: genomför hajken",
                "ledarskap",
                870,
                300,
                true,
                "Genomför hajken som patrullen planerat.",
            ),
        ],
        paths: &[
            ("a01", "a02"),
            ("a01", "a03"),
            ("a02", "a04"),
            ("a03", "a04"),
            ("a02", "a05"),
            ("a05", "a06"),
            ("a06", "a07"),
            ("a07", "a08"),
            ("a04", "a09"),
            ("a04", "a11"),
            ("a09", "a10"),
            ("a11", "a10"),
            ("a10", "a12"),
            ("a08", "a12"),
        ],
        sequence: &["a01", "a03", "a02", "a05", "a04", "a06", "a09", "a11", "a07", "a10", "a08", "a12"],
    },
    DemoMap {
        key: "exempel-sparstigen",
        name: "Spårstigen (exempel)",
        description: "Exempelkarta i prototypen, inte Scouternas program. Stigen går genom skogen, förbi bäcken till lägerplatsen.",
        troop_types: &["baver", "sparare", "upptackare"],
        svg: FOREST_SVG,
        badges: &[
            DemoBadge {
                key: "naturen",
                name: "Naturen",
                description: "Upptäck skogen: fåglar, träd och vatten.",
                color: "#2e7d32",
                required: None,
            },
            DemoBadge {
                key: "tillsammans",
                name: "Tillsammans",
                description: "Bygg, elda och knyt tillsammans med andra.",
                color: "#ad1457",
                required: Some(3),
            },
        ],
        steps: &[
            step("s1", "Stigen börjar", "naturen", 110, 500, false, "Gå ut i skogen och titta efter spår."),
            step("s2", "Lyssna på fåglarna", "naturen", 270, 410, false, "Känn igen tre fåglar på lätet."),
            step(
                "s3",
                "Bygg ett vindskydd",
                "tillsammans",
                300,
                555,
                false,
                "Bygg ett vindskydd av grenar och presenning.",
            ),
            step("s4", "Tänd en eld", "tillsammans", 470, 470, true, "Tänd en eld säkert och släck den ordentligt."),
            step("s5", "Hitta fem träd", "naturen", 440, 290, false, "Känn igen fem träd på bladen eller barken."),
            step("s6", "Knopar", "tillsammans", 625, 380, false, "Knyt råbandsknop och dubbelt halvslag."),
            step("s7", "Bäcken", "naturen", 650, 210, true, "Undersök vad som lever i bäcken."),
            step(
                "s8",
                "Lägerplatsen",
                "tillsammans",
                850,
                300,
                true,
                "Var med och ordna en lägerplats för avdelningen.",
            ),
        ],
        paths: &[
            ("s1", "s2"),
            ("s1", "s3"),
            ("s2", "s5"),
            ("s3", "s4"),
            ("s4", "s6"),
            ("s5", "s7"),
            ("s5", "s6"),
            ("s6", "s8"),
            ("s7", "s8"),
        ],
        sequence: &["s1", "s2", "s3", "s5", "s4", "s6", "s7", "s8"],
    },
];

/// Lägger in exempelkartorna, kopplar steg till avdelningarnas möten och prickar av efter närvaron.
pub async fn seed(tx: &mut PgConnection) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM program_map").execute(&mut *tx).await?;
    for m in MAPS {
        let map_id: Uuid = sqlx::query_scalar(
            "INSERT INTO program_map (key, name, description, troop_types, width, height, background_svg)
             VALUES ($1, $2, $3, $4, 1000, 640, $5) RETURNING id",
        )
        .bind(m.key)
        .bind(m.name)
        .bind(m.description)
        .bind(m.troop_types)
        .bind(m.svg)
        .fetch_one(&mut *tx)
        .await?;
        for b in m.badges {
            sqlx::query("INSERT INTO program_badge (map_id, key, name, description, color, required) VALUES ($1, $2, $3, $4, $5, $6)")
                .bind(map_id)
                .bind(b.key)
                .bind(b.name)
                .bind(b.description)
                .bind(b.color)
                .bind(b.required)
                .execute(&mut *tx)
                .await?;
        }
        for s in m.steps {
            sqlx::query(
                "INSERT INTO program_step (map_id, key, name, description, badge_id, x, y, completion)
                 SELECT $1, $2, $3, $4, (SELECT id FROM program_badge WHERE map_id = $1 AND key = $5), $6, $7, $8",
            )
            .bind(map_id)
            .bind(s.key)
            .bind(s.name)
            .bind(s.description)
            .bind(s.badge)
            .bind(s.x)
            .bind(s.y)
            .bind(if s.leader { "leader" } else { "attendance" })
            .execute(&mut *tx)
            .await?;
        }
        for (from, to) in m.paths {
            sqlx::query(
                "INSERT INTO program_path (from_step, to_step)
                 SELECT f.id, t.id FROM program_step f, program_step t
                 WHERE f.map_id = $1 AND f.key = $2 AND t.map_id = $1 AND t.key = $3",
            )
            .bind(map_id)
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await?;
        }
        // Terminens möten (vanliga möten) i avdelningar med kartans grenar får ett steg var i tur och ordning.
        sqlx::query(
            "WITH term_start AS (
                 SELECT CASE WHEN extract(month FROM now()) >= 7 THEN date_trunc('year', now()) + interval '7 months'
                             ELSE date_trunc('year', now()) END AS d),
             seq AS (SELECT key, n FROM unnest($2::text[]) WITH ORDINALITY AS s(key, n)),
             tm AS (
                 SELECT m.id, row_number() OVER (PARTITION BY m.troop_id ORDER BY m.starts_at) AS n
                 FROM meeting m JOIN body b ON b.id = m.troop_id, term_start
                 WHERE b.troop_type = ANY($3) AND m.kind = 'meeting' AND m.starts_at >= term_start.d)
             INSERT INTO program_meeting_step (meeting_id, step_id)
             SELECT tm.id, st.id FROM tm JOIN seq ON seq.n = tm.n JOIN program_step st ON st.map_id = $1 AND st.key = seq.key",
        )
        .bind(map_id)
        .bind(m.sequence)
        .bind(m.troop_types)
        .execute(&mut *tx)
        .await?;
    }
    // Avprickning efter närvaron. Steg som ledaren ska godkänna är godkända om mötet är äldre än tre veckor.
    sqlx::query(
        "INSERT INTO program_progress (person_id, step_id, status, source, meeting_id, recorded_at, approved_at)
         SELECT a.person_id, ms.step_id,
                CASE WHEN st.completion = 'attendance' OR m.starts_at < now() - interval '21 days' THEN 'done' ELSE 'pending' END,
                'attendance', m.id, m.starts_at + interval '2 hours',
                CASE WHEN st.completion = 'leader' AND m.starts_at < now() - interval '21 days' THEN m.starts_at + interval '1 day' END
         FROM program_meeting_step ms JOIN meeting m ON m.id = ms.meeting_id JOIN program_step st ON st.id = ms.step_id
         JOIN attendance a ON a.meeting_id = m.id AND a.status = 'present' AND NOT a.is_leader
         WHERE m.starts_at < now()
         ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO program_badge_earned (person_id, badge_id, earned_at)
         SELECT p.person_id, s.badge_id, max(coalesce(p.approved_at, p.recorded_at))
         FROM program_progress p JOIN program_step s ON s.id = p.step_id JOIN program_badge b ON b.id = s.badge_id
         WHERE p.status = 'done'
         GROUP BY p.person_id, s.badge_id, b.required
         HAVING count(*) >= coalesce(b.required, (SELECT count(*) FROM program_step x WHERE x.badge_id = s.badge_id))",
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// En ö med hamn, sjö, skog, berg och fyr. Ritad för prototypen.
const ISLAND_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 640">
<defs><pattern id="w" width="48" height="24" patternUnits="userSpaceOnUse"><path d="M0 12 q12 -7 24 0 t24 0" fill="none" stroke="#8fc3da" stroke-width="2"/></pattern></defs>
<rect width="1000" height="640" fill="#bfe0ee"/><rect width="1000" height="640" fill="url(#w)" opacity=".7"/>
<path d="M60 560 C40 470 120 380 210 330 C260 210 380 150 520 150 C640 110 800 90 900 140 C965 200 965 330 935 420 C900 520 780 600 640 612 C480 625 300 622 160 612 C100 606 70 590 60 560Z" fill="#eadfb8" stroke="#cdbd8b" stroke-width="5"/>
<path d="M120 572 C110 500 170 430 250 400 C300 300 400 232 520 222 C620 202 760 182 860 222 C912 272 912 362 882 432 C852 512 752 572 632 577 C472 587 302 587 172 582Z" fill="#b5d79b"/>
<ellipse cx="470" cy="375" rx="70" ry="38" fill="#9fd0e6" stroke="#7fb5cc" stroke-width="3"/>
<g fill="#5f8f4e"><circle cx="330" cy="450" r="16"/><circle cx="352" cy="468" r="14"/><circle cx="312" cy="472" r="13"/><circle cx="520" cy="490" r="15"/><circle cx="545" cy="505" r="13"/><circle cx="700" cy="500" r="16"/><circle cx="725" cy="520" r="14"/><circle cx="680" cy="525" r="12"/><circle cx="400" cy="270" r="13"/><circle cx="420" cy="290" r="12"/></g>
<g fill="#9a9a8e" stroke="#7d7d72" stroke-width="2"><path d="M560 240 L600 170 L640 240Z"/><path d="M610 245 L660 160 L710 245Z"/><path d="M690 250 L730 190 L770 250Z"/></g>
<g fill="#ffffff"><path d="M650 175 L660 160 L670 175Z"/><path d="M590 185 L600 170 L610 185Z"/></g>
<g><rect x="810" y="120" width="16" height="46" fill="#ffffff" stroke="#8a3b30" stroke-width="2"/><rect x="810" y="132" width="16" height="9" fill="#c0392b"/><rect x="810" y="150" width="16" height="9" fill="#c0392b"/><path d="M806 120 L818 104 L830 120Z" fill="#c0392b"/></g>
<g fill="#8d6e4f"><rect x="70" y="540" width="60" height="10" rx="2"/><rect x="78" y="550" width="6" height="18"/><rect x="118" y="550" width="6" height="18"/></g>
<g transform="translate(90 90)" fill="none" stroke="#3f6f86" stroke-width="2"><circle r="34"/><path d="M0 -44 L8 0 L0 44 L-8 0Z" fill="#3f6f86"/><path d="M-44 0 L0 -6 L44 0 L0 6Z" fill="#8fc3da"/></g>
</svg>"##;

/// En skog med stig, bäck, kullar och lägerplats. Ritad för prototypen.
const FOREST_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 640">
<rect width="1000" height="640" fill="#dcebc4"/>
<path d="M0 120 C200 60 380 110 520 70 C700 20 860 60 1000 30 L1000 0 L0 0Z" fill="#c4dca8"/>
<path d="M640 0 C600 80 700 140 660 220 C620 300 720 380 690 460 C670 520 720 590 700 640" fill="none" stroke="#8cc4e0" stroke-width="26" stroke-linecap="round"/>
<path d="M640 0 C600 80 700 140 660 220 C620 300 720 380 690 460 C670 520 720 590 700 640" fill="none" stroke="#b9e0f1" stroke-width="10" stroke-linecap="round"/>
<g fill="#4f7f3f"><path d="M80 300 l20 -50 l20 50Z"/><path d="M110 330 l22 -55 l22 55Z"/><path d="M180 260 l18 -45 l18 45Z"/><path d="M360 200 l20 -50 l20 50Z"/><path d="M390 230 l18 -45 l18 45Z"/><path d="M520 170 l20 -50 l20 50Z"/><path d="M560 560 l20 -50 l20 50Z"/><path d="M600 590 l18 -45 l18 45Z"/><path d="M880 480 l20 -50 l20 50Z"/><path d="M920 520 l22 -55 l22 55Z"/><path d="M780 150 l20 -50 l20 50Z"/><path d="M820 170 l18 -45 l18 45Z"/></g>
<g fill="#7a5a3a"><path d="M835 330 L870 280 L905 330Z" fill="#e0a64a" stroke="#9c6b20" stroke-width="2"/></g>
<g fill="#6d8f5a" opacity=".5"><ellipse cx="250" cy="600" rx="160" ry="40"/><ellipse cx="900" cy="620" rx="140" ry="35"/></g>
</svg>"##;
