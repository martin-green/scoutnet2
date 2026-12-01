# Plan: modulen Märken och programmet

> Version 0.1, 2026-12-01. Del av [modulplanen](../06-moduler.md). Modulens id är `program`.
> Bygger på [analysen](../01-analys-av-scoutnet.md) (märken i Skojjt och admin) och planen (5.1 `badge`, `badge_part`, `badge_progress`, och fas 2 där Skojjt ersätts).

**Underlag som saknas:** planen bygger inte på Scouternas nya program i detalj. Märkenas namn, delmoment, kartor och regler för progressionen ska komma från programgruppen på förbundet. Därför är allt i modulen **data som förbundet lägger in**, och prototypens kartor är påhittade exempel. Öppna frågor finns i avsnitt 11.

## Sammanfattning

Scouternas nya program har märken med en **progression**, och för vissa avdelningar (bland annat äventyrare) en **karta** där scouterna tar sig fram längs olika vägar. Modulen gör programmet till en del av Scoutnet i stället för papper och listor vid sidan om:

- **Programmet är data.** En karta har steg (platser), vägar mellan stegen och märken som består av steg. Förbundet lägger in kartor och märken. Ingen kod skrivs per märke, och en ny karta kräver ingen ny version av Scoutnet.
- **Spelregler som data.** Ett steg öppnas när ett steg före det på kartan är klart, och startsteg är öppna från början. Ett märke är taget när ett visst antal av dess steg är klara. För varje steg anges om **närvaro räcker** eller om **ledaren ska godkänna**.
- **Möten taggas med programsteg.** Ledaren väljer i planeringen vilka steg ett möte genomför. När närvaron registreras prickas steget av för de närvarande, eller läggs som väntande på godkännande om steget kräver det. Ändras närvaron i efterhand rättas avprickningen.
- **Kartan på Min profil.** Scouten (och i målbilden vårdnadshavaren) ser kartan med sin pjäs, vilka vägar som är öppna och vilka märken som är tagna. Scouten kan själv anmäla ett steg som klart, och ledaren godkänner.
- **Ledarens vy per avdelning:** alla scouter mot kartans steg, väntande godkännanden och terminens möten med sina steg.
- **Händelser:** `program.step_completed` och `program.badge_earned`. En kårwebb eller ett märkesförråd kan få dem som webhooks.

## 1. Så fungerar det i dag

- Skojjt har märken med delmoment per scout och avdelning. Det är ett av skälen till att Skojjt används, och det måste finnas i Scoutnet 2 innan Skojjt kan stängas (fas 2).
- Scoutnet admin har en märkeskatalog och v5 har märkestagning, men de används lite och är inte kopplade till möten eller närvaro.
- Kartor och progression finns på papper och i programmaterialet. Ledaren håller ordning på vem som har gjort vad.

## 2. Mål

| Mål | Mätning |
|---|---|
| Ledaren prickar inte av märken separat från närvaron | Andel avprickningar som kommer från taggade möten |
| Scouten ser sin karta och nästa steg utan att fråga ledaren | Användning av fliken på Min profil |
| Skojjts märken kan stängas av | Pilotkårerna använder inte längre Skojjt för märken |
| Ett nytt märke kräver ingen programmerare | Förbundet lägger in märket själv |

## 3. Begrepp

| Begrepp | Betydelse |
|---|---|
| **Karta** | Programmets spelplan för en eller flera grenar (t.ex. äventyrare). Har en bakgrundsbild och ett koordinatsystem. |
| **Steg** | En plats på kartan: något scouten gör. Har position, beskrivning, regel för avprickning och hör oftast till ett märke. |
| **Väg** | En förbindelse från ett steg till ett annat. Flera vägar ger valfrihet: scouten kan ta olika vägar till samma mål. |
| **Märke** | Ett antal steg. Tas när ett visst antal av stegen är klara (alla eller till exempel 3 av 5). |
| **Avprickning** | Att ett steg är klart för en scout: källa (närvaro, ledare, scouten själv), möte och vem som godkände. |

## 4. Spelregler

1. **Start.** Steg utan väg in är öppna från början.
2. **Öppna steg.** Ett steg öppnas när minst ett steg med väg till det är klart. Kartan visar öppna steg som "nästa möjliga".
3. **Avprickning.** Ett steg kan prickas av även om det inte är öppet (scouten kan ha gjort det på ett läger). Kartan visar då steget som klart men utan väg dit.
4. **Närvaro räcker** (`completion = attendance`): närvarande på ett möte som genomför steget ger klart direkt.
5. **Ledaren godkänner** (`completion = leader`): närvaro eller scoutens egen anmälan ger *väntar*, och ledaren godkänner.
6. **Märke.** Taget när antalet klara steg i märket når kravet. Utan krav: alla steg.
7. **Pjäsen** står på det senast avklarade steget, eller vid start.
8. **Ångra.** Ledaren kan ångra en avprickning. Avprickningar från närvaro rättas av sig själva när närvaron ändras, om ingen ledare har godkänt dem.

I målbilden kan förbundet lägga till regler som data, till exempel att ett steg kräver två andra steg (och, inte eller) eller att ett märke bara kan tas i en viss ålder.

## 5. Gränssnittet

| Var | Vem | Innehåll |
|---|---|---|
| Fliken *Märken* i personkortet och på Min profil | Ledare med `program_read`, scouten själv | Kartan med pjäsen, märken med framsteg, knappen *Jag har gjort det här* för scouten |
| *Märken* för avdelningen | Ledare | Scouter × steg, väntande godkännanden, terminens möten där steg kopplas till möten |
| Kort på avdelningens översikt | Ledare med `program_write` | "5 steg väntar på godkännande" |

## 6. Behörighet

| Behörighet | Ger | Standardroller |
|---|---|---|
| `program_read` | Se scouternas framsteg | Avdelningsledare, ledare, assisterande ledare, kårordförande, medlemsregistrerare, förbundsadministratör |
| `program_write` | Koppla steg till möten, pricka av, godkänna och ångra | Avdelningsledare, ledare, assisterande ledare |

Scouten ser alltid sin egen karta och kan anmäla steg för sig själv.

## 7. Datamodell

```
program_map          karta: nyckel, namn, grenar, storlek, bakgrund (SVG)
program_badge        märke på kartan: namn, färg, krav (antal steg)
program_step         steg: märke, position (x, y), regel för avprickning
program_path         väg från ett steg till ett annat
program_meeting_step möte → steg som mötet genomför
program_progress     person × steg: klar eller väntar, källa, möte, vem som godkände
```

Migreringen är [0013_program.sql](../../crates/sn-server/migrations/0013_program.sql). Bakgrunden ritas som en bild (`<image>` i SVG), så att ett skript i en uppladdad SVG aldrig körs.

## 8. API (urval)

| Anrop | Syfte |
|---|---|
| `GET /v1/bodies/{id}/program` | Avdelningens karta, scouternas framsteg, väntande och terminens möten med steg |
| `POST /v1/bodies/{id}/program/progress` | Pricka av, godkänna eller ångra steg för en eller flera scouter |
| `PUT /v1/meetings/{id}/program-steps` | Koppla steg till ett möte |
| `GET /v1/people/{id}/program` | Fliken i personkortet och på Min profil |
| `POST /v1/people/{id}/program/report` | Scouten anmäler ett steg som klart |

## 9. Modulen i systemet

- **Utbyggnadspunkter:** egna behörigheter, fliken *Märken*, kort på översikten, menyval för avdelningen och händelsen `attendance.recorded` från Närvaro.
- **Valfritt beroende till Närvaro.** Utan Närvaro fungerar modulen med avprickning av ledaren och scoutens egna anmälningar. Möten och närvaro läses via Närvaros publika Rust-gränssnitt, inte Närvaros tabeller.
- **Händelser ut:** `program.step_completed` och `program.badge_earned` (person, avdelning, steg eller märke).

## 10. Etapper

| Etapp | Innehåll | Klart när |
|---|---|---|
| 0. Demo i prototypen ✅ | Två exempelkartor (påhittade), steg och vägar som data, möten taggas, avprickning från närvaron, godkännande, kartan på Min profil | Hela flödet kan visas från taggat möte till taget märke. Klart 2026-12-01: rökprovet taggar ett möte, registrerar närvaro och ser stegen prickas av via händelsen. |
| 1. Programmet på riktigt | Förbundets kartor och märken förs in av programgruppen, bilder i modulens lagring, redigering av kartor i gränssnittet | Ett av programmets märken med karta finns i Scoutnet 2 |
| 2. Ersätta Skojjt | Import av märken och delmoment från Skojjt, översikt per avdelning och kår, utskrift för märkesutdelning | Pilotkårerna slutar använda Skojjt för märken |
| 3. Vårdnadshavare och utmärkelser | Kartan för vårdnadshavare, ledarnas utbildningar och utmärkelser i samma katalog (CV) | – |

## 11. Risker och öppna frågor

| Fråga eller risk | Förslag |
|---|---|
| Hur ser programmets regler ut i detalj (vägar, val, krav per märke)? | Programgruppen beskriver dem. Reglerna i avsnitt 4 är en start som täcker vägar med val och "N av M". |
| Får kartorna och märkesbilderna användas i Scoutnet 2? | Bilderna är Scouternas material, liksom logotypen. De ligger som data och omfattas inte av MIT-licensen. |
| Ska scouten själv kunna pricka av? | Ja, men som anmälan som ledaren godkänner. Kåren kan stänga av det (inställning per enhet). |
| Spelkänsla för barn utan att det blir en tävling mellan scouter | Ingen topplista. Scouten ser sin egen karta. Ledaren ser avdelningen. |
| Integritet | Framsteg är inte känsliga uppgifter, men de visas bara för scouten, vårdnadshavare och ledare med behörighet. |
