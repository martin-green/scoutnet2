//! OCR, returkod och betal-QR (docs/moduler/fakturering.md, avsnitt 7).

use chrono::NaiveDate;

/// Kontrollsiffra enligt Luhn (modulus 10), som Bankgirot använder för OCR.
pub fn luhn(digits: &str) -> u32 {
    let sum: u32 = digits
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 0 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                d
            }
        })
        .sum();
    (10 - sum % 10) % 10
}

/// OCR med längdsiffra och kontrollsiffra: termin, löpnummer, längd (antal siffror modulo 10) och Luhn.
pub fn ocr(term_id: i32, serial: i64) -> String {
    let base = format!("{term_id}{serial:06}");
    let length = (base.len() + 2) % 10;
    let with_length = format!("{base}{length}");
    format!("{with_length}{}", luhn(&with_length))
}

/// Om en OCR har rätt längdsiffra och kontrollsiffra.
pub fn ocr_valid(ocr: &str) -> bool {
    if ocr.len() < 3 || !ocr.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let (body, check) = ocr.split_at(ocr.len() - 1);
    let length_ok = body.chars().last().and_then(|c| c.to_digit(10)) == u32::try_from(ocr.len() % 10).ok();
    length_ok && check.chars().next().and_then(|c| c.to_digit(10)) == Some(luhn(body))
}

/// Alfabet utan tecken som är lätta att blanda ihop (0/O, 1/I/L).
const ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// En slumpad returkod, t.ex. `SN2R:7Q4K-M2XD`. 40 bitar slump gör att den inte går att gissa,
/// och den innehåller inget om mottagaren.
pub fn return_ref() -> anyhow::Result<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("slumptal: {e}"))?;
    let chars: String = bytes.iter().map(|b| char::from(ALPHABET[usize::from(b % 31)])).collect();
    Ok(format!("SN2R:{}-{}", &chars[..4], &chars[4..]))
}

/// Normaliserar en skannad kod: returkod (`SN2R:…`), betal-QR (JSON med `iref`) eller OCR.
pub fn parse_scan(raw: &str) -> Option<Scan> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix("SN2R:").or_else(|| s.strip_prefix("sn2r:")) {
        let code = rest.to_uppercase();
        return (code.len() == 9 && code.as_bytes()[4] == b'-').then(|| Scan::ReturnRef(format!("SN2R:{code}")));
    }
    if s.starts_with('{')
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(s)
        && let Some(iref) = v.get("iref").and_then(|i| i.as_str())
    {
        return ocr_valid(iref).then(|| Scan::Ocr(iref.to_owned()));
    }
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == s.chars().filter(|c| !c.is_whitespace()).count() && ocr_valid(&digits))
        .then_some(Scan::Ocr(digits))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Scan {
    ReturnRef(String),
    Ocr(String),
}

/// Betalningsuppgifter enligt UsingQR, som bankappar läser.
#[derive(Debug)]
pub struct PaymentQr<'a> {
    pub payee: &'a str,
    pub org_no: &'a str,
    pub bankgiro: &'a str,
    pub ocr: &'a str,
    pub invoice_date: NaiveDate,
    pub due_date: NaiveDate,
    pub amount_ore: i64,
}

impl PaymentQr<'_> {
    pub fn json(&self) -> String {
        serde_json::json!({
            "uqr": 1,
            "tp": 1,
            "nme": self.payee,
            "cid": self.org_no,
            "iref": self.ocr,
            "idt": self.invoice_date.format("%Y%m%d").to_string(),
            "ddt": self.due_date.format("%Y%m%d").to_string(),
            "due": serde_json::Number::from_f64(f64::from(i32::try_from(self.amount_ore).unwrap_or(i32::MAX)) / 100.0),
            "pt": "BG",
            "acc": self.bankgiro,
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luhn_known_values() {
        assert_eq!(luhn("7992739871"), 3);
        assert_eq!(luhn("12345"), 5);
    }

    #[test]
    fn ocr_has_length_and_check_digit() {
        let o = ocr(20270, 42);
        assert_eq!(o.len(), 13);
        assert!(o.starts_with("20270000042"));
        assert_eq!(&o[11..12], "3", "längdsiffran är 13 modulo 10");
        assert!(ocr_valid(&o));
        let mut wrong = o.clone();
        wrong.replace_range(12..13, if &o[12..] == "0" { "1" } else { "0" });
        assert!(!ocr_valid(&wrong));
    }

    #[test]
    fn scans() {
        let o = ocr(20270, 7);
        assert_eq!(parse_scan(&o), Some(Scan::Ocr(o.clone())));
        assert_eq!(parse_scan(&format!("{{\"uqr\":1,\"iref\":\"{o}\"}}")), Some(Scan::Ocr(o.clone())));
        assert_eq!(parse_scan("sn2r:7q4k-m2xd"), Some(Scan::ReturnRef("SN2R:7Q4K-M2XD".into())));
        assert_eq!(parse_scan("SN2R:kort"), None);
        assert_eq!(parse_scan("12345"), None, "fel kontrollsiffra");
        let r = return_ref().expect("slump");
        assert!(parse_scan(&r).is_some(), "{r}");
    }
}
