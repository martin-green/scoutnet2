//! E-postmeddelanden (MIME) och leverans via SMTP.
//!
//! I prototypen levereras utskick till en lokal testserver (Mailpit, se docker-compose.yml), där de
//! kan läsas på <http://127.0.0.1:8025>. I produktion levererar en EU-baserad e-posttjänst med SPF,
//! DKIM och DMARC (docs/moduler/epostlistor.md, avsnitt 6.3). Klienten här har ingen TLS och ska bara
//! användas mot en server på den egna datorn.

use std::fmt::Write as _;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

/// En bilaga.
#[derive(Debug, Clone)]
pub struct Attachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Ett färdigt meddelande till en mottagare.
#[derive(Debug, Clone)]
pub struct Message {
    pub from_name: String,
    pub from_address: String,
    pub reply_to: Option<String>,
    pub to_name: String,
    pub to_address: String,
    pub subject: String,
    pub list_id: String,
    pub message_id: String,
    pub text: String,
    pub html: String,
    pub attachments: Vec<Attachment>,
}

/// Tar bort radbrytningar, så att ett namn eller en rubrik aldrig kan lägga till egna rubriker.
fn one_line(s: &str) -> String {
    s.chars().filter(|c| *c != '\r' && *c != '\n').collect()
}

/// Rubrik med tecken utanför ASCII som encoded-word (RFC 2047).
fn header_text(s: &str) -> String {
    let s = one_line(s);
    if s.is_ascii() { s } else { format!("=?utf-8?B?{}?=", STANDARD.encode(s.as_bytes())) }
}

fn address(name: &str, addr: &str) -> String {
    let name = header_text(name).replace('"', "'");
    format!("\"{name}\" <{}>", one_line(addr))
}

fn base64_lines(data: &[u8]) -> String {
    let encoded = STANDARD.encode(data);
    encoded.as_bytes().chunks(76).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\r\n")
}

/// Meddelandet som MIME: text och HTML som alternativ, och bilagorna.
pub fn build(m: &Message, date: chrono::DateTime<chrono::Utc>) -> String {
    let mixed = format!("mixed-{}", m.message_id.replace(['<', '>', '@', '.'], ""));
    let alt = format!("alt-{}", m.message_id.replace(['<', '>', '@', '.'], ""));
    let mut out = String::new();
    let _ = write!(out, "From: {}\r\n", address(&m.from_name, &m.from_address));
    if let Some(reply) = &m.reply_to {
        let _ = write!(out, "Reply-To: <{}>\r\n", one_line(reply));
    }
    let _ = write!(out, "To: {}\r\n", address(&m.to_name, &m.to_address));
    let _ = write!(out, "Subject: {}\r\n", header_text(&m.subject));
    let _ = write!(out, "Date: {}\r\n", date.to_rfc2822());
    let _ = write!(out, "Message-ID: {}\r\n", one_line(&m.message_id));
    let _ = write!(out, "List-Id: <{}>\r\n", one_line(&m.list_id));
    out.push_str("MIME-Version: 1.0\r\n");
    let _ = write!(out, "Content-Type: multipart/mixed; boundary=\"{mixed}\"\r\n\r\n");
    let _ = write!(out, "--{mixed}\r\nContent-Type: multipart/alternative; boundary=\"{alt}\"\r\n\r\n");
    for (kind, body) in [("plain", &m.text), ("html", &m.html)] {
        let _ = write!(
            out,
            "--{alt}\r\nContent-Type: text/{kind}; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
            base64_lines(body.as_bytes())
        );
    }
    let _ = write!(out, "--{alt}--\r\n");
    for a in &m.attachments {
        let name = one_line(&a.filename).replace('"', "'");
        let _ = write!(
            out,
            "--{mixed}\r\nContent-Type: {}; name=\"{}\"\r\nContent-Disposition: attachment; filename=\"{}\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
            one_line(&a.content_type),
            header_text(&name),
            header_text(&name),
            base64_lines(&a.data)
        );
    }
    let _ = write!(out, "--{mixed}--\r\n");
    out
}

/// En SMTP-session mot en lokal testserver.
pub struct Smtp {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl std::fmt::Debug for Smtp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Smtp")
    }
}

impl Smtp {
    pub async fn connect(addr: &str) -> anyhow::Result<Self> {
        let stream = tokio::time::timeout(std::time::Duration::from_secs(5), TcpStream::connect(addr)).await??;
        let (r, w) = stream.into_split();
        let mut s = Self { reader: BufReader::new(r), writer: w };
        s.expect(220).await?;
        s.command("EHLO scoutnet2.local", 250).await?;
        Ok(s)
    }

    async fn expect(&mut self, code: u16) -> anyhow::Result<()> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line).await? == 0 {
                anyhow::bail!("servern stängde anslutningen");
            }
            let got: u16 = line.get(..3).and_then(|c| c.parse().ok()).unwrap_or(0);
            if got != code {
                anyhow::bail!("SMTP: väntade {code}, fick {}", line.trim());
            }
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(());
            }
        }
    }

    async fn command(&mut self, cmd: &str, code: u16) -> anyhow::Result<()> {
        self.writer.write_all(format!("{cmd}\r\n").as_bytes()).await?;
        self.expect(code).await
    }

    /// Skickar ett meddelande. Kuvertets avsändare är listans adress.
    pub async fn send(&mut self, envelope_from: &str, to: &str, data: &str) -> anyhow::Result<()> {
        self.command("RSET", 250).await?;
        self.command(&format!("MAIL FROM:<{}>", one_line(envelope_from)), 250).await?;
        self.command(&format!("RCPT TO:<{}>", one_line(to)), 250).await?;
        self.command("DATA", 354).await?;
        // Rader som börjar med en punkt dubbleras (RFC 5321, 4.5.2).
        let stuffed = data.replace("\r\n.", "\r\n..");
        self.writer.write_all(stuffed.as_bytes()).await?;
        if !stuffed.ends_with("\r\n") {
            self.writer.write_all(b"\r\n").await?;
        }
        self.command(".", 250).await
    }

    pub async fn quit(mut self) {
        let _ = self.command("QUIT", 221).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_cannot_be_injected_and_are_encoded() {
        let m = Message {
            from_name: "Karin via Spårhundarna".into(),
            from_address: "sparhundarna@bjorkdalen.lists.scouterna.se".into(),
            reply_to: Some("karin@example.org\r\nBcc: evil@example.org".into()),
            to_name: "Anna".into(),
            to_address: "anna@example.org".into(),
            subject: "Hej\r\nBcc: evil@example.org".into(),
            list_id: "sparhundarna.bjorkdalen.lists.scouterna.se".into(),
            message_id: "<1@scoutnet2>".into(),
            text: "Hej".into(),
            html: "<p>Hej</p>".into(),
            attachments: vec![],
        };
        let raw = build(&m, chrono::Utc::now());
        assert!(!raw.contains("\r\nBcc:"), "{raw}");
        assert!(raw.contains("From: \"=?utf-8?B?"), "namn med å kodas");
        assert!(raw.contains("Content-Type: multipart/alternative"));
    }
}
