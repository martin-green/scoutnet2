//! BgMax, Bankgirots fil med inbetalningar (docs/moduler/fakturering.md, avsnitt 10).
//!
//! Formatet är fasta fält, en post per rad (80 tecken). Tolkningen är strikt: okända poster hoppas
//! över, men fältens längd, belopp och antal kontrolleras mot slutposten. Filen tolkas utan att
//! något i den körs, och storleken är begränsad av API:ets gräns (planen 7.7).

use chrono::NaiveDate;

/// Fritidskortets bankgiro i demon (påhittat). E-hälsomyndigheten känns också igen på namnet.
pub const FRITIDSKORTET_BANKGIRO: &str = "0099990016";
pub const FRITIDSKORTET_NAME: &str = "E-hälsomyndigheten Fritidskortet";

/// En inbetalning i filen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub sender_bankgiro: String,
    pub reference: String,
    pub amount_ore: i64,
    pub serial: String,
    pub payer: String,
    pub paid_on: NaiveDate,
}

impl Payment {
    pub fn is_fritidskortet(&self) -> bool {
        self.sender_bankgiro == FRITIDSKORTET_BANKGIRO || self.payer.to_lowercase().contains("hälsomyndigheten")
    }
}

#[derive(Debug)]
pub struct File {
    pub recipient_bankgiro: String,
    pub payments: Vec<Payment>,
}

/// Fält på position `from`–`to` (1-baserat, räknat i tecken som i specifikationen).
fn field(line: &str, from: usize, to: usize) -> String {
    line.chars().skip(from - 1).take(to + 1 - from).collect::<String>().trim().to_owned()
}

/// Tolkar en BgMax-fil.
pub fn parse(content: &str) -> Result<File, String> {
    let mut lines = content.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next().ok_or("filen är tom")?;
    if !first.starts_with("01BGMAX") {
        return Err("filen är inte en BgMax-fil (TK01 saknas)".into());
    }
    let mut recipient = String::new();
    let mut payments: Vec<Payment> = Vec::new();
    let mut section: Vec<Payment> = Vec::new();
    let mut ended = false;
    for (n, line) in lines.enumerate() {
        if line.chars().count() > 80 {
            return Err(format!("rad {}: längre än 80 tecken", n + 2));
        }
        if ended {
            return Err("poster efter slutposten".into());
        }
        match line.get(..2) {
            Some("05") => recipient = field(line, 3, 12),
            Some("20") => {
                let amount: i64 = field(line, 38, 55).parse().map_err(|_| format!("rad {}: ogiltigt belopp", n + 2))?;
                section.push(Payment {
                    sender_bankgiro: field(line, 3, 12),
                    reference: field(line, 13, 37),
                    amount_ore: amount,
                    serial: field(line, 58, 69),
                    payer: String::new(),
                    paid_on: NaiveDate::MIN,
                });
            }
            Some("26") => {
                if let Some(p) = section.last_mut() {
                    p.payer = field(line, 3, 37);
                }
            }
            Some("15") => {
                let date = NaiveDate::parse_from_str(&field(line, 38, 45), "%Y%m%d")
                    .map_err(|_| format!("rad {}: ogiltigt datum i insättningen", n + 2))?;
                let total: i64 = field(line, 51, 68).parse().map_err(|_| format!("rad {}: ogiltigt belopp", n + 2))?;
                if section.iter().map(|p| p.amount_ore).sum::<i64>() != total {
                    return Err(format!("rad {}: insättningens belopp stämmer inte med betalningarna", n + 2));
                }
                for mut p in section.drain(..) {
                    p.paid_on = date;
                    payments.push(p);
                }
            }
            Some("70") => {
                let count: usize = field(line, 3, 10).parse().map_err(|_| "ogiltig slutpost".to_owned())?;
                if count != payments.len() || !section.is_empty() {
                    return Err(format!("slutposten anger {count} betalningar, filen har {}", payments.len()));
                }
                ended = true;
            }
            _ => {}
        }
    }
    if !ended {
        return Err("slutposten (TK70) saknas".into());
    }
    Ok(File { recipient_bankgiro: recipient, payments })
}

fn pad(s: &str, len: usize) -> String {
    let mut out: String = s.chars().take(len).collect();
    while out.chars().count() < len {
        out.push(' ');
    }
    out
}

/// Skapar en BgMax-fil med betalningarna (för demon och tester).
pub fn generate(recipient_bankgiro: &str, paid_on: NaiveDate, payments: &[(String, i64, String, String)]) -> String {
    let mut out = Vec::new();
    out.push(format!("01{}01{}060000000000P", pad("BGMAX", 20), paid_on.format("%Y%m%d")));
    out.push(format!("05{:0>10}{}SEK", recipient_bankgiro, pad("", 10)));
    for (i, (reference, amount, payer, sender)) in payments.iter().enumerate() {
        out.push(format!("20{:0>10}{}{:018}21{:012}0", sender, pad(reference, 25), amount, 90_000_000 + i));
        out.push(format!("26{}", pad(payer, 35)));
    }
    let total: i64 = payments.iter().map(|p| p.1).sum();
    out.push(format!(
        "15{}{}{:05}{:018}SEK{:08}",
        pad("99999999999999", 35),
        paid_on.format("%Y%m%d"),
        1,
        total,
        payments.len()
    ));
    out.push(format!("70{:08}{:08}{:08}{:08}", payments.len(), 0, 0, 1));
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_fritidskortet() {
        let day = NaiveDate::from_ymd_opt(2027, 2, 10).expect("datum");
        let content = generate(
            "1234567",
            day,
            &[
                ("2027000000123".into(), 55_000, FRITIDSKORTET_NAME.into(), FRITIDSKORTET_BANKGIRO.into()),
                ("2027000000123".into(), 5_000, "Karin Björk".into(), "0005551234".into()),
            ],
        );
        let f = parse(&content).expect("giltig fil");
        assert_eq!(f.recipient_bankgiro, "0001234567");
        assert_eq!(f.payments.len(), 2);
        assert!(f.payments[0].is_fritidskortet());
        assert!(!f.payments[1].is_fritidskortet());
        assert_eq!(f.payments[1].payer, "Karin Björk");
        assert_eq!(f.payments[1].paid_on, day);
        assert_eq!(f.payments[0].amount_ore + f.payments[1].amount_ore, 60_000);
    }

    #[test]
    fn rejects_broken_files() {
        assert!(parse("hej").is_err());
        let day = NaiveDate::from_ymd_opt(2027, 2, 10).expect("datum");
        let good = generate("1", day, &[("1".into(), 100, "A".into(), "2".into())]);
        assert!(parse(&good.replace("70000000010", "70000000020")).is_err(), "fel antal i slutposten");
        let lines: Vec<&str> = good.lines().filter(|l| !l.starts_with("70")).collect();
        assert!(parse(&lines.join("\n")).is_err(), "slutpost saknas");
    }
}
