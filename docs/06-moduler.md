# Moduler i Scoutnet 2

> Version 0.3, 2026-12-01. Förslag till arkitektur, med en fungerande grund i prototypen.
> Hör ihop med [planen](./02-plan.md) (avsnitt 4 och bilaga A) och [prototypen](./03-prototyp.md).
> Planer för enskilda moduler: [Fakturering](./moduler/fakturering.md), [Statsbidrag](./moduler/statsbidrag.md), [E-postlistor](./moduler/epostlistor.md), [Märken och programmet](./moduler/marken.md) och [Aktiviteter](./moduler/aktiviteter.md).
>
> **Ändringar i 0.3:** fem utbyggnadspunkter i kärnan finns nu i prototypen (avsnitt 4.2): behörigheter som modulerna deklarerar, flikar i personkortet, kort på översikten, händelser via en transaktionell outbox och en jobbkö med schemalagda jobb. Modulen Integrationer har webhooks som första mottagare av händelserna (avsnitt 7).

## Sammanfattning

Moduler är först och främst **ett sätt att dela upp arbetet**:
- Utvecklare kan bidra till olika delar av Scoutnet 2 utan att störa varandra.
- Den som har en idé kan komma med en ny modul som pluggas in, **utan att kärnan behöver göras om** (avsnitt 1.1).

Scoutnet 2 byggs därför som en **kärna** och **moduler** ovanpå den. Fakturering, Bidrag, Statsbidrag, Närvaro, Statistik, E-postlistor och Aktiviteter är exempel på moduler. För kårerna betyder det att kåren, distriktet eller förbundet väljer vilka moduler de använder.

Modulerna finns på tre nivåer, och nivån väljs efter hur nära persondatan de behöver komma:

| Nivå | Vad | Vem bygger | Körs | Exempel |
|---|---|---|---|---|
| 1. Inbyggda moduler | Funktioner med full tillgång till kärnan, granskade och levererade med Scoutnet 2 | Scouternas utvecklare och bidragsgivare i det öppna repot | I samma program (modulär monolit) | Närvaro, Bidrag, Statsbidrag, Statistik, Fakturering, E-postlistor, Aktiviteter |
| 2. Regler och inställningar som data | Lokala variationer utan ny kod | Förbundet, distrikt eller kårer, via gränssnittet | Tolkas av en inbyggd modul | Kommunens bidragsregler, avgiftsmodeller, mallar |
| 3. Externa appar | Egna system som använder API:t | Kårer, distrikt och andra organisationer | Hos dem själva | Skojjt under övergången, kårens webbplats, synk till Google Workspace, Discord |

Rekommendationen i korthet:
- **Inbyggda moduler är Rust-crates** med ett gemensamt kontrakt (ett *trait* och ett *manifest*). De kompileras in i samma program. Det ger typkontroll mellan modulerna, en driftmiljö och inga nätverksanrop mellan dem.
- **Moduler slås på och av per enhet** i organisationsträdet. Ett val ärvs nedåt, ett förbund eller distrikt kan låsa valet, och beroenden kontrolleras (Bidrag kräver Närvaro).
- **Kärnan äger personuppgifterna och behörigheten.** En modul läser och ändrar via kärnans gränssnitt. Den kan aldrig se mer än användaren och loggas i samma revisionslogg.
- **Modulerna talar med varandra genom händelser** (en *outbox* i databasen). Samma händelser går via webhooks till externa appar.
- **Inga insticksprogram som laddas vid körning** (`.dll`/`.so`) och inga mikrotjänster från start. Gränserna är tydliga nog för att en modul kan brytas ut senare om det behövs.

Grunden finns redan i prototypen (avsnitt 12). Närvaro, Bidrag, Integrationer och den nya modulen Statistik är byggda som moduler, och kårer, distrikt och förbundet väljer moduler under *Moduler*.

## 1. Varför moduler

### 1.1 För utvecklare: bidra utan att störa andra

Scoutnet 2 är ett öppet projekt (MIT, under Scouterna på GitHub). Det byggs av en liten kärngrupp och av frivilliga som kan en del av verksamheten väl, till exempel en kassör som vill förbättra faktureringen eller en ledare som vill ha bättre e-postlistor. Modulerna ska göra det möjligt för dem att arbeta parallellt.

**Principen: kärnan ändras inte för en modul.**
- En ny modul läggs till genom att **lägga till kod**, inte genom att ändra befintlig kod.
- Behöver en modul något som kärnan saknar, blir det en **generell utbyggnadspunkt** som alla moduler kan använda. Den beslutas som en ADR och byggs en gång.

De tre modulplanerna visar mönstret. De behöver samma få utbyggnadspunkter (avsnitt 13), inte tre olika ändringar i kärnan.

**Det en modul äger:**

| Del | Var (målbild) | I prototypen |
|---|---|---|
| Serverkod | En egen crate, `modules/<id>/server` (`sn-mod-<id>`) | `crates/sn-server/src/modules/<id>/` |
| Webbsidor och komponenter | `modules/<id>/web`. Hittas automatiskt av webbappen (Vite `import.meta.glob`). | `web/src/routes/[kind=kind]/[nr=nr]/<sökväg>/` |
| Databas | Eget schema och egna migreringar med egen migreringstabell | Kärnans migreringar |
| Tester | Egna tester och kontraktstester mot kärnan | Rökprovet |
| Dokumentation | `docs/moduler/<id>.md` (plan och beslut) | Tre planer finns |
| Ägare | En rad i `CODEOWNERS`. Modulens team granskar sin kod. | – |

**Kontraktet är stabilt:**
- Modulerna bygger mot **kärnans SDK** (`sn-core`): inloggad användare och behörighet, revisionslogg, filterspråket, händelser, jobb, inställningar, arkiv och underskrift.
- SDK:n följer semantisk versionering. En brytande ändring kräver en ny huvudversion och en övergångstid, och kontraktstester visar att alla moduler fortfarande fungerar.
- Modulerna använder **inte** kärnans interna typer. Det är vad som gör att kärnan kan utvecklas utan att modulerna går sönder, och tvärtom.

**Plugga in:**
- **Server:** modulens crate läggs till som beroende i serverns sammansättning, eller väljs med en Cargo-feature. Registreringen sker med en rad, eller automatiskt med `inventory`. Katalog, menyval, spärr, aktivering och API-dokumentation följer med.
- **Webb:** modulens sidor hittas automatiskt. Menyval och brödsmulor kommer från manifestet.
- **Databas:** kärnan kör modulens migreringar vid start, i modulens schema.

**Utveckla en modul för sig:**
- Kör kärnan med syntetisk testdata (`seed`) och modulen påslagen.
- CI kör modulens egna tester och kontraktstesterna.
- En ändring i en modul kan bara påverka moduler som uttryckligen beror på den (beroendegrafen mellan crates kontrolleras).

**Granskning:**
- Modulens team granskar modulens kod.
- Kärngruppen granskar ändringar i SDK:n och **vad modulen begär**: behörigheter, dataklasser (planen 5.2), händelser och externa anrop.
- En checklista för personuppgifter gäller för alla moduler som läser kontakt- eller personuppgifter.

**Läget i prototypen:**
- Modulen Statistik lades till med en ny katalog i servern, en rad i `MODULES` och en sidkatalog i webben.
- Brödsmulorna kommer nu från modulkatalogen, så ingen av webbappens kärnfiler behövde ändras.
- **Kvar att lösa i SDK:n:**
  - Behörigheterna är en sluten lista i kärnan. Statistik använder därför `reports_read`. Moduler ska kunna deklarera egna behörigheter.
  - Tabellerna ligger i kärnans migreringar.
  - Webbsidorna ligger i kärnans route-träd.

### 1.2 För kårer, distrikt och förbundet

- **Kårerna är olika.** En liten kår vill ha medlemsregister och närvaro. En stor kår vill också ha fakturering, e-postlistor och läger med anmälan. Det som inte används ska inte synas.
- **Förbundet och distrikten behöver kunna styra.** Till exempel: "Fakturering används av alla kårer från 2028" eller "Bidrag är på i alla kårer i Göteborg".
- **Gradvis införande och piloter.** En ny modul slås på i fem pilotkårer och sedan för alla, utan en separat mekanism för funktionsflaggor. Det gör också flytten från Scoutnet och Skojjt stegvis, modul för modul.
- **Säkerheten blir lättare att granska.** Persondata och behörighet finns på ett ställe. En modul som bara räknar statistik kan granskas för det den gör.

Det här är **inte** målet: en öppen marknad för insticksprogram där vem som helst kan köra kod nära medlemmarnas personuppgifter. Moduler i Scoutnet 2 granskas och levereras med systemet. Fri utbyggnad utan granskning sker som externa appar (nivå 3), med samma skydd som andra integrationer.

## 2. Tre nivåer i detalj

### 2.1 Inbyggda moduler: en modulär monolit

En inbyggd modul är en Rust-crate (i prototypen en katalog) som implementerar kontraktet i avsnitt 4. Servern listar sina moduler i kod och kan byggas med eller utan en modul via Cargo-features.

Varför så:

- **Typsäkerhet över gränserna.** Om Närvaro ändrar sitt publika gränssnitt kompilerar inte Bidrag. Fel upptäcks före driftsättning.
- **En driftmiljö och en databas.** Scouterna drivs till stor del av ideella. Ett program att övervaka, säkerhetskopiera och uppgradera är rätt nivå. Mikrotjänster skulle ge distribuerade transaktioner och fler sätt att läcka data.
- **Transaktioner över modulgränser.** "Ta in från väntelistan och skapa faktura" kan ske i samma transaktion via outboxen, så att inget halvt genomförs.

### 2.2 Regler och inställningar som data

Mycket av variationen mellan kårer och kommuner är regler, inte kod. Exempel som redan finns i prototypen: Göteborgs regler för aktivitetsbidrag (`grant_ruleset`, ålder 7–25 år, minst tre deltagare, 60 minuter med mera) är data som modulen Bidrag tolkar.

- Varje modul kan ha **inställningar per enhet** (`module_setting.settings`, JSON), beskrivna med ett JSON Schema i manifestet. Gränssnittet kan då bygga formuläret automatiskt, och servern validerar.
- **Senare, vid behov: WebAssembly.** Om en kommun har regler som inte går att uttrycka som data kan regeln skrivas som en liten Wasm-komponent (wasmtime, WIT-gränssnitt). Den får in sammankomsten och svarar godkänd eller underkänd, utan nätverk och utan annan data. Det är ett tydligt avgränsat ställe för "kod som data", inte en allmän insticksmodell.

### 2.3 Externa appar

Kårer och andra vill bygga egna saker, som en kårwebb med kalender, synk till Google Workspace eller en Discord-bot. De gör det **utanför** Scoutnet 2, via API:t:

- **Identitet och behörighet via ScoutID.** Appen är en OAuth-klient med *scopes* (`scoutnet.members.read`, `scoutnet.members.contact`, `scoutnet.attendance.write` …). En kårordförande godkänner appen för sin kår.
- **API-nycklar för enkla fall.** De finns redan i prototypen: per kår, med behörigheter, och ingen kan ge en nyckel mer än hen själv får se.
- **Händelser via webhooks.** Det är samma händelser som modulerna använder (avsnitt 7), signerade med HMAC.
- **I menyn som länk.** Appen kan visas under *Moduler → Appar* och i menyn. Den öppnas i ett eget fönster med inloggning via ScoutID, inte inbäddad med åtkomst till Scoutnets sida.
- **Insyn.** Varje hämtning syns för medlemmen under "Vem har sett mina uppgifter", med appens namn. Det fungerar redan för API-nycklar.

### 2.4 Varför inte …

| Alternativ | Varför inte (nu) |
|---|---|
| Insticksprogram som laddas vid körning (`.dll`/`.so`) | Rust har inget stabilt binärgränssnitt. Ett fel i en modul kan krascha allt, och koden får samma åtkomst som kärnan utan granskning. |
| Mikrotjänst per modul | Distribuerade transaktioner, fler hemligheter, fler nätverksvägar för persondata och mer drift för en ideell organisation. Kan göras för en enskild modul senare, eftersom gränserna redan finns. |
| Skriptspråk (Lua, JavaScript) i servern | Svårt att begränsa vad skripten får läsa. Om kod behöver köras som data är Wasm med ett snävt gränssnitt bättre (2.2). |
| Funktionsflaggor i stället för moduler | Flaggor är tillfälliga och tekniska. Moduler är ett begrepp som kårer förstår, med beroenden, behörighet, menyval och data. |

## 3. Kärnan

Kärnan är det som alla behöver och som moduler bygger på:

- **organisationsträdet** (förbund, distrikt, kår, avdelning, patrull) med läsbara nycklar
- **personer**, kontaktuppgifter, vårdnadshavare och hushåll
- **medlemskap**, placeringar, väntelista och roller
- **behörighet** (roller → behörigheter → enheter) och fältmaskning per dataklass
- **revisionsloggen**, inklusive "Vem har sett mina uppgifter"
- **konton och inloggning** via ScoutID, sessioner, API-nycklar och OAuth-klienter
- **listmotorn** (filter, sortering, sparade vyer, export), som moduler kan lägga till kolumner i
- **händelser** (outbox), **jobb** (kö i PostgreSQL) och **designsystemet** i webbappen

Kärnan ska vara liten men inte tom. Det mesta som rör personuppgifter hör hemma här, så att skyddet finns på ett ställe.

## 4. Modulkontraktet

### 4.1 Det som finns i prototypen

```rust
pub struct Manifest {
    pub id: &'static str,              // stabilt id, t.ex. "grants"
    pub name: &'static str,            // "Bidrag"
    pub description: &'static str,
    pub icon: &'static str,
    pub availability: Availability,    // Available eller Planned
    pub default_enabled: bool,
    pub depends_on: &'static [&'static str],
    pub nav: &'static [NavEntry],               // menyval: sökväg, enhetstyper, behörighet
    pub permissions: &'static [PermissionDef],  // egna behörigheter med standardroller
    pub person_tabs: &'static [PersonTab],      // flikar i personkortet
    pub subscribes: &'static [&'static str],    // händelser in, t.ex. "placement.changed" eller "member.*"
    pub schedules: &'static [Schedule],         // jobb med jämna mellanrum
}

pub trait Module: Sync {
    fn manifest(&self) -> &'static Manifest;
    fn router(&self) -> Router<AppState>;              // modulens API-anrop
    fn openapi(&self) -> utoipa::openapi::OpenApi;     // modulens del av API-dokumentationen
    fn handle_event(&self, state, event) -> BoxFuture<anyhow::Result<()>>;  // standard: gör inget
    fn run_job(&self, state, job) -> BoxFuture<anyhow::Result<()>>;         // schemalagda och egna jobb
}

pub static MODULES: &[&dyn Module] =
    &[&attendance::Attendance, &grants::Grants, &statistics::Statistics, &integrations::Integrations];
```

Ett manifest som inte använder alla utbyggnadspunkter avslutas med `..Manifest::EMPTY`.

Kärnan gör resten automatiskt:
- Modulens anrop under `/v1/bodies/{id}/…` och `/v1/people/{id}/…` **spärras** när modulen är av för enheten eller personens enhet (404 med felkoden `module_disabled`).
- **Menyn** byggs av manifesten, utifrån vilka moduler som är på och vad användaren får se.
- **Behörigheterna** läggs till i rollerna, och katalogen `GET /v1/permissions` visar alla behörigheter med namn, modul och roller.
- **Personkortet** får modulernas flikar (`module_tabs`) när modulen är på för personens enhet och den inloggade har behörigheten, eller är personen själv.
- **Händelser** som modulen prenumererar på lämnas över i jobbkön, med återförsök. Händelser för en enhet där modulen är av hoppas över.
- **Schemalagda jobb** köas av kärnan, och bara en instans kör varje körning.
- **OpenAPI** slås ihop, med en tagg per modul.
- **Beroenden** kontrolleras både när en modul slås på eller av och vid varje anrop.

Koden finns i [crates/sn-server/src/modules/](../crates/sn-server/src/modules/mod.rs).

### 4.2 Utbyggnadspunkter i målbilden

| Utbyggnadspunkt | Modulen bidrar med | Exempel | Prototypen |
|---|---|---|---|
| API och OpenAPI | `router()`, `openapi()` | `/v1/bodies/{id}/statistics` | ✅ |
| Menyval | `NavEntry` med enhetstyper och behörighet | Närvaro för kår och avdelning | ✅ |
| Spärr och beroenden | `depends_on`, automatisk spärr | Bidrag kräver Närvaro | ✅ |
| Kolumner och filter i medlemslistan | Fält med SQL-uttryck, dataklass och behörighet | Närvaro %, Avgift | Delvis: kolumnen Närvaro döljs när modulen är av, men SQL:en ligger kvar i kärnan |
| Flikar i personkortet | `PersonTab` i manifestet, ett eget anrop `GET /v1/people/{id}/…` och komponenten `web/src/lib/modules/<id>/PersonTab.svelte` | Närvaro, Fakturor, Anmälningar, Märken | ✅ Närvaro (även på Min profil) |
| Kort på översikten | Komponenten `web/src/lib/modules/<id>/BodyCard.svelte` | "Registrera närvaro", "12 obetalda fakturor" | ✅ Närvaro |
| Behörigheter och rollmallar | `PermissionDef` i manifestet: nyckel, namn, beskrivning och standardroller | `billing_manage` till kassören | ✅ `attendance_read` och `attendance_write` ägs av Närvaro |
| Händelser | `subscribes` och `handle_event`. Egna händelser med `events::publish` i samma transaktion som ändringen. | E-postlistor uppdateras när någon byter avdelning | ✅ Outbox och utdelning. Integrationer skickar webhooks. |
| Schemalagda jobb | `schedules` och `run_job`. Egna jobb med `jobs::enqueue`. | Påminnelser om obetalda fakturor | ✅ Integrationer gallrar leveranser varje dygn |
| Inställningar per enhet | JSON Schema i manifestet | Bidrag: kommun och regeluppsättning | Kolumnen `settings` finns |
| Databas | Eget schema och egna migreringar | `billing.invoice` | Nej (sqlx 0.9 stöder egen migreringstabell och schema per modul) |
| GDPR | Export av en persons data, gallring, radering | Fakturor sparas i 7 år (bokföringslagen) | Nej |
| Drift | Hälsokontroll och mätvärden per modul | Kölängd för utskick | Nej |

Det som återstår i kontraktet för målbilden:

```rust
pub trait Module: Send + Sync {
    // … som i 4.1, och dessutom:
    fn migrations(&self) -> Option<sqlx::migrate::Migrator> { None }   // eget schema och egen tabell
    fn member_fields(&self) -> &'static [ListField] { &[] }           // kolumner och filter
    fn settings_schema(&self) -> Option<&'static str> { None }        // JSON Schema
    fn gdpr(&self) -> Option<&'static dyn GdprHooks> { None }         // export, gallring, radering
}
```

### 4.3 Hur utbyggnadspunkterna fungerar i prototypen

**Behörigheter.** `Permission` är en nyckel (`members_read`, `attendance_write`), inte en uppräkning i kärnan. Kärnans behörigheter är konstanter i [authz.rs](../crates/sn-server/src/authz.rs). En modul deklarerar sina i manifestet med vilka roller som får dem som standard, och kärnan bygger rollernas behörigheter av båda en gång vid start. Ett enhetstest kontrollerar att varje nyckel är unik, att modulens nycklar börjar med modulens id och att rollerna finns. I OpenAPI är en behörighet en sträng med alla kända nycklar som tillåtna värden, så webbappens typ blir lika noggrann som förut.

**Flikar och kort.** Servern bestämmer vilka flikar som visas: `PersonDetail.module_tabs`. Webbappen hittar komponenterna med `import.meta.glob` i [web/src/lib/modules/](../web/src/lib/modules/index.ts) och laddar dem först när de visas. Kärnans sidor (personkortet, Min profil och översikten) nämner ingen modul vid namn.

**Händelser och jobb.** Se avsnitt 7. Tabellerna finns i [migration 0011](../crates/sn-server/migrations/0011_events_jobs.sql) och koden i [events.rs](../crates/sn-server/src/events.rs) och [jobs.rs](../crates/sn-server/src/jobs.rs).

## 5. Aktivering per enhet

Reglerna är implementerade och testade i prototypen:

1. **Standardläge.** Varje modul har ett standardläge i manifestet. Planerade moduler är alltid av.
2. **Närmaste val gäller.** Ett val på förbundet gäller alla. Ett distrikt kan välja annorlunda för sina kårer, och en kår för sig själv. Avdelningar och patruller följer sin kår.
3. **Låsning.** Ett förbund eller distrikt kan låsa sitt val. Då gäller det översta låsta valet, och underliggande enheter kan inte ändra det (409, "Statistik är låst av Älvstadens scoutdistrikt"). Kårens eget val sparas och gäller igen om låset tas bort.
4. **Beroenden.** En modul är bara på om allt den kräver är på. Det går inte att stänga av Närvaro medan Bidrag är på (409, "Bidrag kräver Närvaro. Stäng av Bidrag först.").
5. **Behörighet.** Kårordförande, distriktsordförande och förbundsadministratör får välja moduler (`modules_manage`). Varje ändring loggas i revisionsloggen.

Det här händer när en modul stängs av:
- dess anrop svarar 404 med `module_disabled`
- menyvalen försvinner, och gamla länkar visar en förklaring med länk till *Moduler*
- integrationer som använder modulen slutar fungera
- **data finns kvar**, så att modulen kan slås på igen

Händelser för en enhet där modulen är av når inte modulen (jobbet markeras `skipped`). I målbilden gallras också data enligt modulens regler om den varit av länge.

Exempel:

```mermaid
flowchart TD
  F["Scouterna (förbundet)<br/>Fakturering: på, låst"] --> D1["Älvstadens distrikt<br/>Statistik: på<br/>Bidrag: på"]
  F --> D2["Sjöstadens distrikt<br/>(inga egna val)"]
  D1 --> K1["Björkdalens kår<br/>Bidrag: av (eget val)"]
  D1 --> K2["Ekbackens kår<br/>ärver allt"]
  K1 --> A1["Spårhundarna<br/>följer kåren"]
```

Data: tabellen `module_setting (body_id, module_id, enabled, locked, settings, updated_by, updated_at)` ([migration 0010](../crates/sn-server/migrations/0010_modules.sql)). Läget räknas fram av en ren funktion (`modules::resolve`), som har enhetstester för arv, låsning och beroenden.

## 6. Data och gränser

- **Varje modul äger sina tabeller** i ett eget PostgreSQL-schema (`attendance.meeting`, `billing.invoice`). Den har egna migreringar med egen migreringstabell, vilket sqlx 0.9 stöder (`Migrator::dangerous_set_table_name`, `create_schema`).
- **Moduler läser kärnan via ett läsgränssnitt** (Rust-API och vyer som `member_current`). De skriver aldrig direkt i kärnans tabeller, utan via kärnans tjänster. Där finns validering, behörighet och revisionslogg.
- **Moduler läser inte varandras tabeller.** Bidrag använder Närvaros publika Rust-gränssnitt (i prototypen terminshjälparna), eller händelser.
- **Främmande nycklar går från modul till kärna** (`person_id`), aldrig tvärtom. När en person raderas skickar kärnan en händelse, och varje modul raderar eller avidentifierar sin data (GDPR-krok).
- **Gränserna kontrolleras automatiskt:**
  - Beroendegrafen mellan crates kontrolleras i CI.
  - Varje modul får en egen databasroll med rättigheter bara till sitt schema och kärnans läsvyer.
  - Ett arkitekturtest stoppar SQL mot andra modulers scheman.

I prototypen ligger tabellerna kvar i kärnans schema och migreringar. Flytten görs när modulerna blir egna crates (avsnitt 13).

## 7. Händelser mellan moduler

Kärnan skriver händelser i en **outbox-tabell i samma transaktion** som ändringen. I samma transaktion köas ett jobb per modul som prenumererar. Jobbkön lämnar sedan över händelsen till modulens hanterare, och modulen Integrationer skickar den vidare som webhook till externa system. Leveransen sker minst en gång, så hanterarna måste tåla dubbletter (idempotens).

Jobbkön ligger i PostgreSQL (`FOR UPDATE SKIP LOCKED`), så flera instanser kan dela på den utan något extra system. `NOTIFY` väcker kön när en transaktion sparas, så en händelse når modulen inom några millisekunder. Ett jobb som misslyckas försöks igen efter 5 s, 10 s, 20 s och så vidare, högst 8 gånger. Ett jobb vars instans dör tas av en annan instans när låset går ut. Klara jobb gallras efter en vecka och händelser efter 90 dagar.

En händelse innehåller id:n och namn på det som ändrats, aldrig personuppgifter. Mottagaren hämtar uppgifterna med sina egna behörigheter. Modulernas egna händelser börjar med modulens id.

| Händelse | Skickas när | Används av | Prototypen |
|---|---|---|---|
| `member.joined` | Någon blir medlem eller tas in från väntelistan | Fakturering (terminsavgift), E-postlistor, appar | ✅ Massåtgärden *Ta in* |
| `member.left` | Medlemskap avslutas | Fakturering (makulera ej förfallna), E-postlistor (ta bort) | Nej (avslut finns inte ännu) |
| `placement.changed` | Byte av avdelning eller patrull | E-postlistor, Närvaro (deltagarlista) | ✅ Massåtgärderna *Flytta* och *Ta in* |
| `role.assigned` / `role.ended` | Funktionärsroll ändras | E-postlistor ("alla ledare"), registerutdrag | Nej |
| `person.contact_changed` | E-post eller telefon ändras | E-postlistor, appar | Nej |
| `person.erased` | En person raderas (GDPR) | Alla moduler | Nej |
| `attendance.recorded` | Närvaron för ett möte är registrerad eller ändrad (Närvaros egen händelse) | Bidrag, Statistik, Märken (avprickning av programsteg) | ✅ |
| `invoice.paid` | En faktura är betald | Aktiviteter (bekräfta anmälan) | Nej |

**Webhooks (modulen Integrationer).** Kåren lägger till en mottagare med adress och val av händelser under *Integrationer*. Modulen prenumererar på händelserna och köar en leverans per mottagare och händelse. Varje leverans är ett jobb med återförsök. Anropen följer [Standard Webhooks](https://www.standardwebhooks.com): rubrikerna `webhook-id`, `webhook-timestamp` och `webhook-signature` med HMAC-SHA256. Skyddet mot SSRF godtar bara `https` till publika adresser, följer inga omdirigeringar och ansluter till den adress som kontrollerades. *Skicka test* skickar `integrations.ping` genom hela kedjan. Leveransloggen visar status, svarskod och tid, och gallras efter 30 dagar.

Exempel: en ny medlem tas in från väntelistan.

```mermaid
sequenceDiagram
  participant UI as Medlemsregistrerare
  participant Core as Kärnan
  participant Outbox
  participant Bill as Fakturering
  participant Mail as E-postlistor
  participant App as Kårens webbplats (app)
  UI->>Core: Ta in i Spårhundarna
  Core->>Core: Medlemskap och placering, revisionslogg
  Core->>Outbox: member.joined, placement.changed (samma transaktion)
  Outbox-->>Bill: member.joined → faktura för terminsavgift
  Outbox-->>Mail: placement.changed → lägg till i "Spårhundarna – vårdnadshavare"
  Outbox-->>App: webhook (om appen prenumererar och är godkänd för kåren)
```

## 8. Behörighet och dataskydd

- **Modulerna deklarerar sina behörigheter** (t.ex. `billing_read`, `billing_manage`) och vilka roller som får dem som standard. Det finns i prototypen (avsnitt 4.3). Kärnan avgör behörigheten, i målbilden med Cedar (planen 7.3). Modulerna frågar bara kärnan.
- **Fält klassas** (grund, kontakt, personlig, känslig, ekonomi). Maskning, export och loggning blir då lika i alla moduler. En kolumn som en modul lägger till i medlemslistan maskas på samma sätt som kärnans.
- **En modul ser aldrig mer än användaren.** En app eller nyckel får aldrig mer än den som godkände den. Det är redan implementerat för API-nycklar.
- **Läsning av personuppgifter loggas** via kärnans revisionslogg och syns för medlemmen.
- **Statistik visar bara antal.** I målbilden döljs små grupper (färre än 3) för den som inte får se personerna.

## 9. Webbappen

- **Menyn kommer från servern.** `BodyDto.nav` innehåller de aktiva modulernas menyval som användaren får se. Inget behöver hårdkodas när en modul läggs till.
- **Avstängda moduler.** En undersida till en modul som är av visar en förklaring med länk till *Moduler*, och anropar inte modulens API.
- **Sidor per modul.** I prototypen ligger modulernas sidor under `web/src/routes/[kind=kind]/[nr=nr]/<sökväg>/`. I målbilden ligger modulens komponenter i `web/src/modules/<id>/`, och sidorna är tunna. Sidorna laddas först när de används (koddelning per route).
- **Platser för modulernas komponenter** hittas automatiskt i `web/src/lib/modules/<id>/` ([index.ts](../web/src/lib/modules/index.ts)): `PersonTab.svelte` för personkortet och Min profil, och `BodyCard.svelte` för översikten. Modulens egna anrop ligger i samma katalog (`api.ts`). Kolumner i listan återstår.
- **Enhetlig design.** Modulerna använder samma komponenter (listan, personkortet, kort, dialoger) och samma designsystem. Det är kravet som gör att Scoutnet 2 känns som ett system.

## 10. Externa appar och integrationer

- **Appregister** per förbund, distrikt eller kår:
  - Appen är registrerad som OAuth-klient i ScoutID med de scopes den behöver.
  - Kårens ordförande godkänner, och kan återkalla, åtkomsten för kåren.
  - Godkända appar visas under *Moduler → Appar* och kan få ett menyval som länk.
- **Granskning.** Appar som vill ha personnummer eller känsliga uppgifter granskas av Scouterna och märks "Granskad".
- **Kompatibilitet.** Modulen Integrationer erbjuder Scoutnets gamla format (`/api/group/memberlist`), så att Skojjt och andra integrationer kan flytta utan omskrivning. Den modulen kan stängas av helt när ingen längre använder det gamla formatet.

## 11. De föreslagna modulerna

| Modul | Innehåll | Kräver | Händelser in → ut | Status |
|---|---|---|---|---|
| ✅ **Närvaro** (`attendance`) | Terminsplanering, närvaro i mobilen, kalender (iCal), fliken Närvaro i personkortet | – | – → `attendance.recorded` | Modul i prototypen |
| 📄 **Bidrag** (`grants`) | Kommunala aktivitetsbidrag: kommunens regler som data, kontroll per sammankomst, DAK-export. Senare även lägerbidrag. | Närvaro | `attendance.recorded` → – | Modul i prototypen |
| 🏛️ **Statsbidrag** (`state_grant`) | Statsbidrag från MUCF via Scouterna: medlemsföreningar på kår-, avdelnings- eller patrullnivå, ögonblicksbild 31/12, årsmöten i mobilen, förifylld ansökan, godkännande med ScoutID, revision och utbetalning | – (använder Närvaro, Fakturering och E-postlistor om de är på) | `placement.changed`, `membership.confirmed`, `attendance.recorded` → `state_grant.*` | **Modul i prototypen** (etapp 0), [plan](./moduler/statsbidrag.md) |
| 📊 **Statistik** (`statistics`) | Medlemsutveckling, ålder och kön, scouter per ledare, närvaro per gren, väntelista | – (använder Närvaro om den är på) | – | **Ny modul** i prototypen |
| 🔌 **Integrationer** (`integrations`) | API-nycklar per kår, Scoutnet-kompatibelt API, webhooks med signerade händelser | – | `member.*`, `placement.changed`, `attendance.recorded` → webhooks | Modul i prototypen |
| 💳 **Fakturering** (`billing`) | Kansliets terminsfakturering i omgångar med brytdatum, påminnelser, returpost som skannas in, betalningar från Bankgiro, Swish och Fritidskortet (hela eller delar av avgiften) till rätt person, återbetalning till rätt källa, avräkning till kår och distrikt, SIE4. Tar över avgiftsfälten från kärnan. | – | `member.joined`, `member.left`, `person.address_changed` → `invoice.*`, `membership.confirmed` | **Modul i prototypen** (etapp 0), [plan](./moduler/fakturering.md) |
| ✉️ **E-postlistor** (`mailing_lists`) | Standardlistor per avdelning, listor från medlemslistans filter med vårdnadshavare som målgrupp, adresser som går att komma ihåg (`ledare@<kår>.lists.scouterna.se`) med kontroll av avsändaren, utskick med formatering och bilagor, arkiv för föräldrar, studsar, synk till Google Workspace och M365 | – (använder Närvaro om den är på) | `member.*`, `placement.changed`, `role.*`, `person.contact_changed`, `guardian.changed` → `list.*`, `email.bounced` | **Modul i prototypen** (etapp 0), [plan](./moduler/epostlistor.md) |
| 🏕️ **Aktiviteter** (`activities`) | Arrangemang och läger: listan med Mina, För dig och Alla, anmälan, formulär, program med pass och kurser, avanmälan med avbokningsregler, deltagarlistor, specialkost, incheckning | – (använder Fakturering och Närvaro om de är på) | `invoice.paid` → `activities.registered`, `activities.cancelled`, `activities.promoted` | **Modul i prototypen** (etapp 0), [plan](./moduler/aktiviteter.md) |
| 🧭 **Märken och programmet** (`program`) | Programmets märken och progression som data, med kartor där scouten flyttar sin pjäs. Möten taggas med programsteg och närvaron prickar av. Ledaren godkänner. Scouten och vårdnadshavare ser kartan på Min profil. | – (använder Närvaro om den är på) | `attendance.recorded` → `program.step_completed`, `program.badge_earned` | **Modul i prototypen** (etapp 0), [plan](./moduler/marken.md) |

"Använder X om den är på" är ett **valfritt beroende**. Modulen fungerar utan X men får mer funktion med den. Statistik visar till exempel närvaro per gren bara när Närvaro är på. Det är redan implementerat.

Planerna visar också hur modulerna hänger ihop utan att bero hårt på varandra:
- **Betalningar till statsbidraget.** Fakturering skriver *bekräftat medlemskap* i kärnan när en faktura är betald. Statsbidrag läser det för att avgöra vilka medlemmar som räknas.
- **Årsmötet blir ett möte.** Statsbidrag använder Närvaro för årsmötets närvaro och verksamhetsredovisning.
- **Felaktiga kontaktuppgifter.** Returpost (Fakturering) och studsande e-post (E-postlistor) markerar kontaktuppgifter som felaktiga på samma sätt i kärnan. Kåren ser båda på samma ställe.

## 12. Så ser det ut i prototypen

- **Under *Moduler*** (kårordförande, distriktsordförande eller förbundsadministratör) visas varje modul:
  - om den är på eller av, och varifrån valet kommer ("Ärvt från Älvstadens scoutdistrikt")
  - om valet är låst, och vad modulen kräver
  - planerade moduler, utgråade

  Här slår man på och av, låser valet för underliggande enheter eller går tillbaka till det ärvda valet.
- **Menyn** följer modulerna. När Bidrag stängs av för kåren försvinner Bidrag ur menyn, även för avdelningarna. Gamla länkar visar en förklaring.
- **API:t:**
  - `GET /v1/modules` ger katalogen.
  - `GET /v1/bodies/{id}/modules` visar läget per enhet.
  - `PUT /v1/bodies/{id}/modules/{module}` med `{enabled, locked}` ändrar valet. `enabled: null` ger tillbaka det ärvda valet.
  - En avstängd modul ger 404 med `module_disabled`.
  - `GET /v1/permissions` visar alla behörigheter, kärnans och modulernas, med roller.
  - `GET /v1/people/{id}/attendance` är Närvaros flik i personkortet.
  - `GET|POST /v1/bodies/{id}/webhooks`, `DELETE /v1/webhooks/{id}` och `POST /v1/webhooks/{id}/ping` hanterar kårens webhooks.
- **Rökprovet** prövar katalog, menyval, behörighet, beroenden, spärr (även via mötes-id och person-id), låsning, planerade moduler, statistiken, behörighetskatalogen, fliken i personkortet och webhooks. En mottagare i rökprovet tar emot händelserna och kontrollerar signaturen. Det har nu 121 kontroller.

### Lägga till en modul

Modulen Statistik byggdes så här. Rust-delen är cirka 400 rader, och modulen har en sida i webbappen.

1. Skapa `crates/sn-server/src/modules/<id>/mod.rs` med manifest (id, namn, beskrivning, beroenden, menyval, och vid behov behörigheter, flikar, händelser och schemalagda jobb) och `impl Module`.
2. Skriv anropen i samma katalog, med `#[utoipa::path]` och en `router()`. Använd `load_visible_body` och behörigheterna för att avgöra vem som får se vad.
3. Lägg till modulen i `MODULES` i [modules/mod.rs](../crates/sn-server/src/modules/mod.rs), efter de moduler den beror på (ett enhetstest kontrollerar ordningen). Det är den enda raden i befintlig kod som ändras.
4. Lägg sidan i `web/src/routes/[kind=kind]/[nr=nr]/<sökväg>/+page.svelte` och eventuella `PersonTab.svelte` och `BodyCard.svelte` i `web/src/lib/modules/<id>/`. Kör `npm run api:types` för typerna.
5. Lägg till kontroller i `scripts/smoke.py`.

Menyval, brödsmulor, spärr, aktivering per enhet, beroenden, behörigheter i rollerna, flikar, kort, händelser, jobb och API-dokumentation följer med automatiskt.

## 13. Vägen framåt

1. **Klart i prototypen:**
   - kontrakt och katalog
   - aktivering per enhet med arv, låsning och beroenden
   - spärr, meny och brödsmulor från modulerna
   - nio moduler: Närvaro, Bidrag, Statistik, Integrationer, Märken (med exempelkartor), E-postlistor, Fakturering, Statsbidrag och Aktiviteter. Alla planerade moduler finns nu i etapp 0, och katalogen har inga planerade moduler kvar.
   - utbyggnadspunkterna behörigheter, flikar i personkortet, kort på översikten, händelser (outbox) och jobb, med webhooks i Integrationer som första mottagare
2. **Fas 1 (fundament): kärnans SDK.** Utbyggnadspunkterna nedan gör att planerade moduler kan byggas utan att kärnan görs om. Varje punkt byggs en gång och används av flera moduler.

   | Utbyggnadspunkt i kärnan | Behövs av | Prototypen |
   |---|---|---|
   | SDK-crate (`sn-core`) och en crate per modul, med registrering utan kärnändring | Alla | |
   | Behörigheter som moduler deklarerar, med standardroller och tidsbegränsade tilldelningar | Fakturering, Statsbidrag, E-postlistor, Märken | ✅ (tidsbegränsning finns redan på rolltilldelningar) |
   | Eget schema och egna migreringar per modul | Alla | |
   | Outbox (händelser), jobb och inkommande webhooks med signaturkontroll | Fakturering (BgMax, Swish), E-postlistor (studsar, inkommande), Statsbidrag (ögonblicksbild), Märken | ✅ outbox, jobb och utgående webhooks. Inkommande återstår. |
   | Kontaktuppgifters status: felaktig adress, studsande och bekräftad e-post | Fakturering (returpost), E-postlistor (studsar, kontroll av avsändaren) | Delvis: felaktig adress (`services::mark_address_invalid`). E-post återstår. |
   | Kortnamn per enhet, unikt i landet och med reserverade gamla namn | E-postlistor (listadresser) | |
   | Bekräftat medlemskap per termin (`membership_term`) | Fakturering (skriver), Statsbidrag och Statistik (läser) | ✅ `services::confirm_term` |
   | Filterspråket som tjänst ("vilka matchar den här vyn?") | E-postlistor, Fakturering (urval), Statsbidrag | ✅ `routes::members::matching_people` |
   | Kolumner, filter, flikar och kort från moduler | Alla | ✅ flikar och kort. Kolumner och filter återstår. |
   | Arkiv per enhet och underskrift med ScoutID (step-up, hash av dokumentet) | Statsbidrag (protokoll), Fakturering (PDF), E-postlistor (bilagor) | Delvis: PDF-skrivaren i kärnan (`src/pdf.rs`) och underskrift med hash i Statsbidrag. Arkivet återstår. |
   | Filer och bilder per modul (lagring med storleksgräns, typkontroll och virussökning) | Märken (kartor och märkesbilder), E-postlistor (bilagor), Statsbidrag (protokoll) | |
   | Webbsidor som hittas automatiskt i `modules/<id>/web` | Alla | Delvis: komponenter i `web/src/lib/modules/<id>/`, sidorna ligger kvar under `routes` |

3. **Fas 2–5:** bygg modulerna i planens ordning: Närvaro och Bidrag (med Märken, eftersom Skojjts märken ska ersättas i fas 2), E-postlistor, Fakturering och Statsbidrag, Aktiviteter. Varje modul piloteras i några kårer genom att slås på bara där.
   - Varje plan har en **etapp 0**: en demo i prototypen på ungefär en vecka, som kan byggas i dag ovanpå prototypens kärna.
   - Etapperna därefter kräver utbyggnadspunkterna ovan.
4. **Externa appar:** appregister och webhooks när OAuth-scopes finns i ScoutID (planen 6.2–6.3).

## 14. Risker och hur de hanteras

| Risk | Hantering |
|---|---|
| För många, för små moduler | En modul är något en kår kan välja att inte använda. Tekniska lager (export, sök, behörighet) är kärna, inte moduler. |
| Modulgränser som läcker (direkt SQL mot andras tabeller) | Egna scheman, databasroller per modul och arkitekturtester i CI |
| Kombinationer som inte testas | Få moduler och en liten beroendegraf. Rökprovet kör med alla på och med var och en av. |
| Prestanda för kontrollen per anrop | Två små frågor per anrop (under 1 ms). Kan cachas i minnet och uppdateras med `LISTEN/NOTIFY`. |
| Data i avstängda moduler | Data finns kvar, och omfattas av modulens gallringsregler och GDPR-krokar |
| Modul som ändrar beteende i kärnan | Modulen kan bara lägga till, via utbyggnadspunkterna. Kärnans regler (behörighet, maskning, revisionslogg) går inte att stänga av. |
| Kärnan blir en flaskhals för nya utbyggnadspunkter | Kärngruppen äger SDK:n och prioriterar de punkter som flera moduler behöver (tabellen i avsnitt 13). Förslag på nya punkter går som ADR med ett konkret modulbehov. |
| SDK:n ändras så att moduler går sönder | Semantisk versionering, övergångstid för brytande ändringar och kontraktstester för alla moduler i CI |
