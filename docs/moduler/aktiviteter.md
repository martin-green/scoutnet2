# Plan: modulen Aktiviteter

> Version 0.1, 2026-12-01. Del av [modulplanen](../06-moduler.md). Modulens id är `activities`.
> Bygger på planen (3 och 9.6 *Hitta arrangemang*, fas 5) och [analysen](../01-analys-av-scoutnet.md) (8.5 arrangemang i produktion).

## Sammanfattning

Arrangemang är läger, hajker, kurser och evenemang som en kår, ett distrikt, en region eller förbundet ordnar. I dag finns två listor med olika urval, och det man är anmäld till kan försvinna bakom standardfiltret. Modulen ger:

- **En lista med tre flikar:**
  - **Mina:** det jag och mina barn är anmälda till eller står på väntelista för.
  - **För dig:** öppna arrangemang från min kedja (kår, distrikt, region och förbundet) som riktar sig till mig, efter gren, ålder eller roll.
  - **Alla:** alla arrangemang jag får se.
- **Status på varje rad:** anmäld, väntelista, "anmälan stänger om 3 dagar", fullt. Knappen säger vad som går: *Anmäl*, *Avanmäl*.
- **Program som data:** pass och programpunkter (kurser, workshoppar) med tid och kapacitet, som deltagaren väljer vid anmälan.
- **Avanmälan som självservice** med avbokningsregler som data ("efter 5 december: 50 % av avgiften"). Platsen går till den som står först på väntelistan.
- **För arrangören:** deltagarlista med specialkost, väntelista och incheckning.
- **Möten är inte arrangemang.** Avdelningens möten finns i modulen Närvaro.

## 1. Mål

| Mål | Mätning |
|---|---|
| Hitta ett arrangemang man är anmäld till på under 10 s | Användartest (planen, avsnitt 1) |
| Färre frågor om anmälan och avanmälan till arrangörerna | Supportärenden |
| Inga dubbla listor | En lista med tre flikar |

## 2. Begrepp

| Begrepp | Betydelse |
|---|---|
| **Arrangemang** | Något med datum, plats och anmälan, som en enhet ordnar. Typ: hajk, läger, kurs, evenemang. |
| **Arrangör** | En enhet (avdelning, kår, distrikt, förbundet). Visas med sammanhang: "Spårarna, Björkdalens scoutkår". |
| **Målgrupp** | Grenar (avdelningstyper), ålder och roller. Tom målgrupp: alla i arrangörens kedja. |
| **Pass** | En programpunkt med tid och kapacitet. |
| **Anmälan** | Person, status (anmäld, väntelista, avanmäld), specialkost, valda pass, incheckning. |
| **Avbokningsregel** | Från ett datum: andel av avgiften som tas ut vid avanmälan. |

## 3. Behörighet

| Behörighet | Ger | Standardroller |
|---|---|---|
| `activities_manage` | Skapa arrangemang för enheten, se deltagare, specialkost och checka in | Förbundsadministratör, distriktsordförande, kårordförande, avdelningsledare |

Var och en anmäler sig själv och sina barn (vårdnadshavare). Specialkost syns bara för arrangören och den anmälda.

## 4. Modulen i systemet

- **Utbyggnadspunkter:** egna behörigheter, fliken *Arrangemang* i personkortet och på Min profil (listan med tre flikar för den inloggade), menyval *Arrangemang* för arrangörer.
- **Händelser ut:** `activities.registered`, `activities.cancelled`, `activities.promoted` (från väntelistan). E-postlistor och kårens system kan reagera på dem.
- **Valfria beroenden:** Fakturering (avgift och avbokning, etapp 2), Närvaro (lägrets närvaro som underlag för lägerbidrag).

## 5. Etapper

| Etapp | Innehåll | Klart när |
|---|---|---|
| 0. Demo i prototypen ✅ | Listan med Mina, För dig och Alla, status per rad, anmälan och avanmälan med avbokningsregel, väntelista som flyttas upp, pass, arrangörens deltagarlista med specialkost och incheckning | Hela flödet kan visas för en scout, en vårdnadshavare och en arrangör. Klart 2026-12-01: listan finns under fliken Arrangemang på Min profil, arrangören under menyvalet Arrangemang. |
| 1. Formulär och mallar | Frågor vid anmälan (versionerat schema), mallar för återkommande arrangemang, QR-incheckning | Ett distriktsläger anmäls i Scoutnet 2 |
| 2. Betalning | Avgifter och tillval via Fakturering, Swish, återbetalning efter avbokningsregeln | Avgiften betalas utan manuell avstämning |
| 3. Kurser | Kursflödet för Folkhögskolan: kursteam, katalog, intyg och CV | Fem kurser genomförda i Scoutnet 2 |

## 6. Öppna frågor

| Fråga | Förslag |
|---|---|
| Får ledare anmäla scouter i sin avdelning? | Ja i etapp 1, med vårdnadshavarens godkännande. |
| Ska arrangemang synas för icke-medlemmar? | Publika arrangemang (t.ex. prova-på) i en senare etapp, utan inloggning. |
