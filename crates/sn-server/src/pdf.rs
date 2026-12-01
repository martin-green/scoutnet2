//! En minimal PDF-skrivare i kärnan för modulernas dokument (fakturor, protokoll): en A4-sida med text i standardtypsnitten (Helvetica),
//! linjer och QR-koder som fyllda rutor. Inga externa resurser och inget som körs i PDF:en.

#![expect(clippy::cast_precision_loss, reason = "koordinater och antal moduler och tecken är små tal")]

use std::fmt::Write as _;

use qrcode::{Color, EcLevel, QrCode};

/// En sida som byggs upp med text, linjer och QR-koder. Koordinater i millimeter från övre vänstra hörnet.
#[derive(Debug, Default)]
pub struct Page {
    ops: String,
}

const MM: f64 = 72.0 / 25.4;
const HEIGHT_MM: f64 = 297.0;

/// Text som WinAnsi (Windows-1252), som standardtypsnitten använder. Tecken som saknas blir `?`.
fn win_ansi(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c {
            '–' => 0x96,
            '—' => 0x97,
            '€' => 0x80,
            '•' => 0x95,
            '’' => 0x92,
            c if (c as u32) < 0x100 && !(0x80..0xA0).contains(&(c as u32)) => u8::try_from(c as u32).unwrap_or(b'?'),
            _ => b'?',
        })
        .collect()
}

fn pdf_string(s: &str) -> String {
    let mut out = String::from("(");
    for b in win_ansi(s) {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(char::from(b));
            }
            0x20..=0x7E => out.push(char::from(b)),
            _ => {
                let _ = write!(out, "\\{b:03o}");
            }
        }
    }
    out.push(')');
    out
}

impl Page {
    /// Text med vänsterkant `x` och baslinje `y` (mm). `bold` ger Helvetica-Bold.
    pub fn text(&mut self, x: f64, y: f64, size: f64, bold: bool, text: &str) {
        let font = if bold { "F2" } else { "F1" };
        let _ = writeln!(
            self.ops,
            "BT /{font} {size:.1} Tf {:.2} {:.2} Td {} Tj ET",
            x * MM,
            (HEIGHT_MM - y) * MM,
            pdf_string(text)
        );
    }

    /// Text som slutar vid `right` (mm). Bredden uppskattas, vilket räcker för belopp.
    pub fn text_right(&mut self, right: f64, y: f64, size: f64, bold: bool, text: &str) {
        let width_mm = text.chars().count() as f64 * size * 0.5 / MM;
        self.text(right - width_mm, y, size, bold, text);
    }

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let _ = writeln!(
            self.ops,
            "0.6 w {:.2} {:.2} m {:.2} {:.2} l S",
            x1 * MM,
            (HEIGHT_MM - y1) * MM,
            x2 * MM,
            (HEIGHT_MM - y2) * MM
        );
    }

    pub fn rect_fill(&mut self, x: f64, y: f64, w: f64, h: f64, gray: f64) {
        let _ = writeln!(
            self.ops,
            "{gray:.2} g {:.2} {:.2} {:.2} {:.2} re f 0 g",
            x * MM,
            (HEIGHT_MM - y - h) * MM,
            w * MM,
            h * MM
        );
    }

    /// En QR-kod med övre vänstra hörnet i (`x`, `y`) och sidan `size` (mm), inklusive tyst zon.
    pub fn qr(&mut self, x: f64, y: f64, size: f64, data: &str) -> anyhow::Result<()> {
        let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M)
            .map_err(|e| anyhow::anyhow!("QR-kod: {e:?}"))?;
        let n = code.width();
        let modules = n + 8;
        let cell = size / modules as f64;
        let colors = code.to_colors();
        let _ = writeln!(self.ops, "0 g");
        for row in 0..n {
            for col in 0..n {
                if colors[row * n + col] == Color::Dark {
                    let cx = x + (col + 4) as f64 * cell;
                    let cy = y + (row + 4) as f64 * cell;
                    let _ = writeln!(
                        self.ops,
                        "{:.3} {:.3} {:.3} {:.3} re",
                        cx * MM,
                        (HEIGHT_MM - cy - cell) * MM,
                        cell * MM + 0.01,
                        cell * MM + 0.01
                    );
                }
            }
        }
        let _ = writeln!(self.ops, "f");
        Ok(())
    }

    /// Sidan som en PDF-fil.
    pub fn finish(self, title: &str) -> Vec<u8> {
        let content = self.ops.into_bytes();
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> /Contents 6 0 R >>"
                .to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(), content, b"\nendstream".to_vec()].concat(),
            format!("<< /Title {} /Producer (Scoutnet 2) >>", pdf_string(title)).into_bytes(),
        ];
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1,
                objects.len()
            )
            .as_bytes(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_pdf_with_swedish_text_and_qr() {
        let mut p = Page::default();
        p.text(20.0, 30.0, 12.0, true, "Faktura – Björkdalens scoutkår (åäö)");
        p.qr(150.0, 20.0, 30.0, "SN2R:7Q4K-M2XD").expect("qr");
        let pdf = p.finish("Faktura");
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("\\226"), "tankstreck som WinAnsi 0x96");
        assert!(text.contains("Bj\\366rkdalens"), "ö som WinAnsi");
        assert!(text.contains(" re\n"), "QR-kodens rutor");
    }
}
