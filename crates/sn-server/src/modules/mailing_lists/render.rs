//! Formatering av utskick: ett litet textformat (rubriker, fet och kursiv stil, listor, länkar)
//! blir HTML och ren text. All text escapas, och länkar tillåts bara till `https`, `http` och `mailto`,
//! så ett utskick kan aldrig innehålla skript.

use std::fmt::Write as _;

/// Fält som fylls i per mottagare: `{förnamn}`, `{barnets_namn}`, `{avdelning}`.
#[derive(Debug, Clone, Default)]
pub struct Fields {
    pub first_name: String,
    pub child_name: String,
    pub troop: String,
}

/// Fyller i fälten. Okända fält lämnas som de är.
pub fn fill(text: &str, f: &Fields) -> String {
    text.replace("{förnamn}", &f.first_name)
        .replace("{barnets_namn}", if f.child_name.is_empty() { &f.first_name } else { &f.child_name })
        .replace("{avdelning}", &f.troop)
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn safe_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:"))
        && !url.chars().any(|c| c.is_whitespace() || c == '"' || c == '<' || c == '>')
}

/// Text i en rad: `**fet**`, `*kursiv*` och `[text](https://…)`. Escapar allt annat.
fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
        {
            let _ = write!(out, "<strong>{}</strong>", inline(&after[..end]));
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix('*')
            && let Some(end) = after.find('*')
            && end > 0
        {
            let _ = write!(out, "<em>{}</em>", inline(&after[..end]));
            rest = &after[end + 1..];
        } else if let Some(after) = rest.strip_prefix('[')
            && let Some(close) = after.find("](")
            && let Some(end) = after[close + 2..].find(')')
        {
            let label = &after[..close];
            let url = &after[close + 2..close + 2 + end];
            if safe_url(url) {
                let _ = write!(out, "<a href=\"{}\">{}</a>", escape(url.trim()), inline(label));
            } else {
                out.push_str(&escape(label));
            }
            rest = &after[close + 3 + end..];
        } else {
            let c = rest.chars().next().unwrap_or_default();
            out.push_str(&escape(&c.to_string()));
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// Textformatet som HTML.
pub fn to_html(text: &str) -> String {
    let mut out = String::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut list: Option<(&str, Vec<&str>)> = None;
    let flush_p = |out: &mut String, p: &mut Vec<&str>| {
        if !p.is_empty() {
            let lines: Vec<String> = p.iter().map(|l| inline(l)).collect();
            let _ = write!(out, "<p>{}</p>", lines.join("<br>"));
            p.clear();
        }
    };
    let flush_l = |out: &mut String, l: &mut Option<(&str, Vec<&str>)>| {
        if let Some((tag, items)) = l.take() {
            let _ = write!(out, "<{tag}>");
            for i in items {
                let _ = write!(out, "<li>{}</li>", inline(i));
            }
            let _ = write!(out, "</{tag}>");
        }
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        let numbered = trimmed.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if trimmed.is_empty() {
            flush_p(&mut out, &mut paragraph);
            flush_l(&mut out, &mut list);
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            flush_p(&mut out, &mut paragraph);
            flush_l(&mut out, &mut list);
            let _ = write!(out, "<h3>{}</h3>", inline(h));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            flush_p(&mut out, &mut paragraph);
            flush_l(&mut out, &mut list);
            let _ = write!(out, "<h2>{}</h2>", inline(h));
        } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            flush_p(&mut out, &mut paragraph);
            if list.as_ref().is_some_and(|(t, _)| *t != "ul") {
                flush_l(&mut out, &mut list);
            }
            list.get_or_insert(("ul", Vec::new())).1.push(item);
        } else if let Some((_, item)) = numbered {
            flush_p(&mut out, &mut paragraph);
            if list.as_ref().is_some_and(|(t, _)| *t != "ol") {
                flush_l(&mut out, &mut list);
            }
            list.get_or_insert(("ol", Vec::new())).1.push(item);
        } else {
            flush_l(&mut out, &mut list);
            paragraph.push(line);
        }
    }
    flush_p(&mut out, &mut paragraph);
    flush_l(&mut out, &mut list);
    out
}

/// Textformatet som ren text: markeringar för fet och kursiv stil tas bort, och länkar skrivs ut.
pub fn to_text(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let mut l = line.trim_end().to_owned();
        while let Some(start) = l.find('[')
            && let Some(close) = l[start..].find("](").map(|c| c + start)
            && let Some(end) = l[close..].find(')').map(|e| e + close)
        {
            let label = l[start + 1..close].to_owned();
            let url = l[close + 2..end].to_owned();
            l.replace_range(start..=end, &format!("{label} ({url})"));
        }
        out.push_str(&l.replace("**", ""));
        out.push('\n');
    }
    out
}

/// Utskicket i kårens mall: rubrik med kårens namn, texten och en rad om varför man får det.
pub fn wrap_html(unit: &str, list: &str, body_html: &str) -> String {
    format!(
        "<!doctype html><html lang=\"sv\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"></head>\
         <body style=\"margin:0;background:#f4f1ea;font-family:system-ui,-apple-system,Segoe UI,sans-serif;color:#1d2b30\">\
         <div style=\"max-width:640px;margin:0 auto;background:#fff\">\
         <div style=\"background:#003660;color:#fff;padding:16px 24px;font-weight:700\">{unit}</div>\
         <div style=\"padding:8px 24px 16px;line-height:1.5\">{body_html}</div>\
         <div style=\"padding:12px 24px;font-size:12px;color:#5b6b70;border-top:1px solid #e3ded2\">\
         Du får det här via {list}. Alla utskick finns också under Min profil i Scoutnet.</div></div></body></html>",
        unit = escape(unit),
        list = escape(list),
    )
}

/// Ser ut att innehålla ett personnummer: ÅÅMMDD-NNNN eller ÅÅÅÅMMDD(-)NNNN med rimlig månad och dag.
pub fn looks_like_national_id(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '+')).any(|token| {
        let (date, rest) = match token.find(['-', '+']) {
            Some(i) => (&token[..i], &token[i + 1..]),
            None if token.len() == 12 => (&token[..8], &token[8..]),
            None => return false,
        };
        let date_ok = |d: &str| {
            let md = &d[d.len() - 4..];
            let (m, day) = (md[..2].parse::<u32>().unwrap_or(0), md[2..].parse::<u32>().unwrap_or(0));
            (1..=12).contains(&m) && (1..=31).contains(&day)
        };
        (date.len() == 6 || date.len() == 8)
            && rest.len() == 4
            && date.chars().chain(rest.chars()).all(|c| c.is_ascii_digit())
            && date_ok(date)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        let html = to_html(
            "# Hej {förnamn}!\n\nVi ses **på torsdag** kl *18*.\n\n- Matsäck\n- Kläder efter väder\n\n1. Ett\n2. Två",
        );
        assert_eq!(
            html,
            "<h2>Hej {förnamn}!</h2><p>Vi ses <strong>på torsdag</strong> kl <em>18</em>.</p>\
             <ul><li>Matsäck</li><li>Kläder efter väder</li></ul><ol><li>Ett</li><li>Två</li></ol>"
        );
    }

    #[test]
    fn html_and_scripts_are_escaped() {
        let html = to_html("<script>alert(1)</script> [klicka](javascript:alert(1)) [ok](https://scouterna.se)");
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains("<a href=\"https://scouterna.se\">ok</a>"), "{html}");
        assert!(!to_html("[x](https://a.se\" onmouseover=\"y)").contains("onmouseover=\""));
    }

    #[test]
    fn plain_text_and_fields() {
        assert_eq!(to_text("Läs **mer** [här](https://a.se)"), "Läs mer här (https://a.se)\n");
        let f = Fields { first_name: "Karin".into(), child_name: "Juni".into(), troop: "Spårhundarna".into() };
        assert_eq!(fill("Hej {förnamn}, {barnets_namn} i {avdelning}", &f), "Hej Karin, Juni i Spårhundarna");
    }

    #[test]
    fn national_id_warning() {
        assert!(looks_like_national_id("Juni 150301-1234 kommer"));
        assert!(looks_like_national_id("200503011234"));
        assert!(!looks_like_national_id("Ring 070-1234567"));
        assert!(!looks_like_national_id("Möte 2026-12-01 kl 18"));
    }
}
