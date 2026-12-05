# Plan: synkronisering av tiltakshistorikk (tiltak-kafka-adapter)

## Problem og tilnærming

Appen har en periodekonsument og en arbeidsliste i Postgres. Den skal:

1. Konsumere `paw.arbeidssokerperioder-v1` og holde en arbeidsliste med aktive perioder i Postgres.
2. Kjøre en skedulert jobb hvert 10. minutt som synkroniserer hver arbeidssøker. Vellykket synkroniserte arbeidssøkere blir klare for ny synkronisering etter 2 timer.
3. Hente alle identer fra `paw_kafka_key_gen` og tiltakshistorikk fra Mulighetsrommet.
4. Publisere endret tiltakshistorikk på `paw.arbeidsmarkedstiltak-beta-v1` og oppdatere status i samme transaksjon (todo 11).

Arkitekturen skal tåle flere instanser. Instansene koordinerer gjennom `tiltak_synk` i Postgres.

## Arkitektur

| Område | Valg | Begrunnelse |
|---|---|---|
| Skedulering | `tokio::time::interval` med `MissedTickBehavior::Delay` | Samme mønster som `veileder-oppgave`. Ingen ny avhengighet. Kjøringer i samme instans overlapper aldri. |
| Koordinering mellom instanser | `VENTER` → `AKTIV` med `FOR UPDATE SKIP LOCKED` i claim, `synk_id` som vakt ved statusoppdatering | To instanser får disjunkte batcher uten å vente på hverandre. 0 rader fra claim betyr at ingen ledige `VENTER` finnes. Trenger ikke leader election eller distribuert lås. |
| Kilde til arbeidslisten | HWM-konsument (`paw_kafka::hwm`) på periode-topic, Avro via schema registry, `eksterne_hendelser::Periode` | Samme mønster som `kartlegging-api`. |
| Identer | `paw_key_gen_client::finn_identiteter`, send alle `FOLKEREGISTERIDENT` (gjeldende og historiske) | API-et krever historiske identer for komplett historikk. |
| Auth mot Mulighetsrommet og key-gen | Entra M2M via `texas_client` | Avklart med Mulighetsrommet. |
| Ukjente enum-verdier | `Ukjent(String)` | Nye tiltakstyper skal ikke stoppe jobben. |
| Lagring av tiltakshistorikk | Bare kontrollrader `(deltakelse_id, oppdatert_tidspunkt)` i `tiltak_deltakelse` | Innholdet går bare videre i Kafka-meldingen. Kontrollradene avgjør om historikken er endret, slik at uendret historikk ikke publiseres på nytt. |
| Kafka-key | `arbeidssoeker_id` fra key-gen, 8 byte big-endian | `record_key` er ikke unik. En person med periode har alltid `arbeidssoeker_id`. |

### Tabellene `arbeidssoekere` og `tiltak_synk`

```sql
CREATE TABLE arbeidssoekere
(
    periode_id       UUID PRIMARY KEY,
    identitetsnummer VARCHAR(20)  NOT NULL,
    periode_startet  TIMESTAMP(6) NOT NULL
);

CREATE TABLE tiltak_synk
(
    periode_id    UUID PRIMARY KEY REFERENCES arbeidssoekere (periode_id) ON DELETE CASCADE,
    synk_id       UUID         NOT NULL,
    status        VARCHAR(20)  NOT NULL,
    status_endret TIMESTAMP(6) NOT NULL,
    sist_kjoert   TIMESTAMP(6) NOT NULL,
    antall_feil   INT          NOT NULL
);

CREATE INDEX arbeidssoekere_identitetsnummer_idx ON arbeidssoekere (identitetsnummer);
CREATE INDEX tiltak_synk_status_idx ON tiltak_synk (status, status_endret);
```

Todo 11 la til tabellen i `20261127010000_tiltak_deltakelse.sql`. `20261203010000_endre_tiltak_deltakelse.sql` endrer den til denne strukturen:

```sql
CREATE TABLE tiltak_deltakelse
(
    periode_id          UUID         NOT NULL REFERENCES arbeidssoekere (periode_id) ON DELETE CASCADE,
    deltakelse_id       UUID         NOT NULL,
    oppdatert_tidspunkt TIMESTAMP(6) NOT NULL,
    opphav              VARCHAR(20)  NOT NULL,
    PRIMARY KEY (periode_id, deltakelse_id, opphav)
);
```

- `tiltak_deltakelse` holder siste publiserte mengde deltakelser per periode. `oppdatert_tidspunkt` lagres i UTC. `opphav` er `ARENA`, `TEAM_KOMET`, `TEAM_TILTAK` eller `UKJENT`. Tabellen har ikke fnr eller deltakelsesinnhold.
- `arbeidssoeker_id` lagres ikke. Jobben og konsumenten henter den fra key-gen hver gang. Endres den (identitetsmerge), blir siste melding på gammel key liggende. Slike orphan-meldinger er akseptert.
- Ny periode gir nye rader, og CASCADE fra `arbeidssoekere` fjerner kontrollradene til den gamle. Historikken sendes da på nytt.

- Konsumenten skriver bare til `arbeidssoekere`. Init-steget i jobben oppretter manglende rader i `tiltak_synk`, både for perioder som allerede ligger i dev og for nye perioder.
- Ved periodeslutt slettes raden i `arbeidssoekere`. Postgres sletter raden i `tiltak_synk` via `ON DELETE CASCADE`.
- En person har aldri mer enn én aktiv periode.

Tidsfeltene er `TIMESTAMP(6)` uten tidssone. Bruk UTC konsekvent (`timezone('UTC', now())`). `sist_kjoert` er tidspunktet for siste kjøring, vellykket eller ikke. Nye rader får `sist_kjoert = 'epoch'`.

## Synkroniseringsjobben

Hver kjøring får en ny `synk_id` (UUIDv4) og kjører fem steg i fast rekkefølge. Et feilet steg logges og stopper ikke resten av kjøringen.

| # | Steg | Overgang | Betingelse |
|---|------|----------|------------|
| 1 | init | (ingen rad) → `VENTER` | periode i `arbeidssoekere` uten rad i `tiltak_synk` |
| 2 | feilet | `FEILET` → `VENTER` | `antall_feil < maks_feil_per_rad` (10) |
| 2 | feilet | `FEILET` → `AVBRUTT` | `antall_feil >= maks_feil_per_rad` |
| 2 | feilet | `AKTIV` → `VENTER` | `status_endret < now - aktiv_timeout` (krasjet instans) |
| 3 | avbrutt | `AVBRUTT` → `VENTER`, `antall_feil = 0` | `sist_kjoert < now - synk_interval` (2 timer) |
| 4 | ferdig | `FERDIG` → `VENTER`, `antall_feil = 0` | `sist_kjoert < now - synk_interval` (2 timer) |
| 5 | normal | `VENTER` → `AKTIV` → `FERDIG`/`FEILET` | batcher på `batch_size` (100) til ingen `VENTER` gjenstår eller kvoten er brukt |

Steg 1–4 er idempotente og trygge å kjøre fra flere instanser samtidig.

Konsekvenser:

- `FEILET` prøves på nytt ved hver kjøring, altså hvert 10. minutt, i opptil 10 forsøk. Deretter blir raden `AVBRUTT` i 2 timer og får 10 nye forsøk.
- `FEILET` → `VENTER` nullstiller ikke `antall_feil`. Ellers når raden aldri grensen og blir aldri `AVBRUTT`.

### SQL

Steg 1, init:

```sql
INSERT INTO tiltak_synk (periode_id, synk_id, status, status_endret, sist_kjoert, antall_feil)
SELECT a.periode_id, $1, 'VENTER', timezone('UTC', now()), 'epoch'::timestamp, 0
FROM arbeidssoekere a
WHERE NOT EXISTS (SELECT 1 FROM tiltak_synk t WHERE t.periode_id = a.periode_id)
ON CONFLICT (periode_id) DO NOTHING;
```

Steg 2–4 og frigi bruker samme mal i `update_status_by_betingelse` (`update_status_sql!`). `$1` er verdien til `Betingelse`, `$2` er ny status, `$3` er `nullstill_feil` og `$4` er gammel status:

```sql
UPDATE tiltak_synk
SET status = $2, status_endret = timezone('UTC', now()),
    antall_feil = CASE WHEN $3 THEN 0 ELSE antall_feil END
WHERE status = $4 AND <betingelse>;
```

| `Betingelse` | SQL |
|---|---|
| `AntallFeilMinst(n)` | `antall_feil >= $1` |
| `AntallFeilUnder(n)` | `antall_feil < $1` |
| `StatusEndretFoer(t)` | `status_endret < ($1 AT TIME ZONE 'UTC')` |
| `SistKjoertFoer(t)` | `sist_kjoert < ($1 AT TIME ZONE 'UTC')` |
| `SynkId(id)` | `synk_id = $1` |

Tidsgrensen `t` regnes ut i Rust med `SynkConfig::synk_interval_grensed()` (`Utc::now() - synk_interval`) eller `aktiv_timeout_grensed()` (`Utc::now() - aktiv_timeout`) og bindes som `DateTime<Utc>`.

| Steg | `fra` → `til` | `Betingelse` | `nullstill_feil` |
|---|---|---|---|
| 2 | `FEILET` → `AVBRUTT` | `AntallFeilMinst(maks_feil_per_rad)` | `false` |
| 2 | `FEILET` → `VENTER` | `AntallFeilUnder(maks_feil_per_rad)` | `false` |
| 2 | `AKTIV` → `VENTER` | `StatusEndretFoer(aktiv_timeout-grense)` | `false` |
| 3 | `AVBRUTT` → `VENTER` | `SistKjoertFoer(grense)` | `true` |
| 4 | `FERDIG` → `VENTER` | `SistKjoertFoer(grense)` | `true` |
| frigi | `AKTIV` → `VENTER` | `SynkId(synk_id)` | `false` |

De tre oppdateringene i steg 2 kjøres i én transaksjon.

Steg 5, claim av én batch (`FOR UPDATE SKIP LOCKED`):

```sql
WITH kandidater AS (
    SELECT periode_id FROM tiltak_synk
    WHERE status = 'VENTER'
    ORDER BY sist_kjoert, periode_id
    LIMIT $2
    FOR UPDATE SKIP LOCKED
)
UPDATE tiltak_synk t
SET status = 'AKTIV', synk_id = $1, status_endret = timezone('UTC', now())
FROM kandidater k, arbeidssoekere a
WHERE t.periode_id = k.periode_id
  AND a.periode_id = t.periode_id
  AND t.status = 'VENTER'
RETURNING t.periode_id, a.identitetsnummer;
```

- `FOR UPDATE SKIP LOCKED` låser kandidatene og hopper over rader som en annen instans har låst. En claim venter aldri på en annen instans, og to samtidige claims får disjunkte sett.
- Fordi låste rader hoppes over i stedet for å filtreres bort etterpå, fyller claim batchen med neste ledige rader. 0 rader betyr at ingen ledige `VENTER` finnes. Rader som ble hoppet over, holder på å bli `AKTIV` hos en annen instans.
- `AND t.status = 'VENTER'` på den ytre raden beholdes som ekstra vakt. Den koster nesten ingenting.
- `RETURNING` gir nøyaktig radene som fikk jobbens `synk_id`.
- Claim kjøres i en kort, egen transaksjon (`begin`, claim, `commit`). Radlåsene holdes bare i millisekunder.
- Isolasjonsnivå må være `READ COMMITTED` (default).
- Rekkefølgen etter `sist_kjoert` er streng bare per instans. Radene en instans hopper over, tas av den andre.
- `40001` (serialization_failure) og `40P01` (deadlock) behandles som en tom claim, ikke som feil. De teller ikke mot `maks_feil_per_kjoering`. Med `SKIP LOCKED` skal de i praksis ikke oppstå.
- Andre feil fra claim avslutter steg 5 med `slutt = None` i `BatchResult`. De teller ikke mot `maks_feil_per_kjoering`. Frigi kjøres likevel.

Steg 5, resultat per rad (`update_resultat`, vakt på `synk_id` og `AKTIV`, `$3` er `FERDIG` eller `FEILET`):

```sql
UPDATE tiltak_synk
SET status        = $3,
    status_endret = timezone('UTC', now()),
    sist_kjoert   = timezone('UTC', now()),
    antall_feil   = CASE WHEN $3 = 'FERDIG' THEN 0 ELSE antall_feil + 1 END
WHERE periode_id = $1 AND synk_id = $2 AND status = 'AKTIV';
```

0 rader påvirket betyr at perioden er slettet eller raden er tatt over. Jobben logger det på debug med `periode_id` og teller det ikke som feil.

### Normal synk per arbeidssøker

1. `paw_key_gen_client::finn_identiteter`, filtrer `Folkeregisterident` (gjeldende og historiske). Tom liste gir `SynkFeil::IngenIdenter` og `FEILET`. Mangler `arbeidssoeker_id`, gir det `SynkFeil::ManglerArbeidssoekerId` og `FEILET`.
2. `mulighetsrommet_client::hent_historikk(identer)`. Ett kall per arbeidssøker.
3. Resten skjer i én transaksjon (se «Flyt per arbeidssøker» under). `FERDIG` settes i den transaksjonen.
4. Feil gir rollback og `FEILET` i egen transaksjon. Alle feiltyper fra key-gen, Mulighetsrommet, database og publisher gir `FEILET`, også 401 og 403.

Jobben venter `request_grace_time` etter hver rad, også når den feilet (rate limit), og `batch_grace_time` før neste batch.

Stoppbetingelse for batchløkken:

1. Claim returnerer rader: behandle dem og hent neste batch.
2. Claim returnerer 0 rader: løkken er ferdig (`BatchOutcome::IngenVentende`).
3. Processoren ber om stopp (feilgrense nådd): løkken er ferdig (`BatchOutcome::Stoppet`).
4. Kvoten er brukt opp: løkken er ferdig (`BatchOutcome::KvoteBrukt`). Se «Spredning av synk over 12 timer».

Det trengs ingen ekstra sjekk mot `VENTER` og ingen teller for tomme claims.

### Avbrudd av kjøringen

Telleren for feil per kjøring er en lokal variabel i jobben, ikke en kolonne. Den starter på 0 for hver kjøring og hver instans, og teller alle feil i steg 5.

Når telleren når `maks_feil_per_kjoering` (10), stopper jobben behandlingen av batchen og henter ingen nye batcher.

Etter steg 5, uansett hvordan løkken endte, settes gjenværende `AKTIV`-rader med denne `synk_id` tilbake til `VENTER` uten å øke `antall_feil`. Det dekker både avbrudd og rader der statusoppdateringen feilet. Jobben logger `synk_id` og antall rader som ble satt tilbake. Neste kjøring tar dem.

Feil i statusoppdateringen teller også mot `maks_feil_per_kjoering`. 0 rader påvirket teller ikke.

Frigi (`frigi_aktive`) bruker malen i `update_status_by_betingelse` med `AKTIV` → `VENTER`, `Betingelse::SynkId(synk_id)` og `nullstill_feil = false` (se SQL). Antallet havner i `BatchResult.frigitt` og logges i sluttloggen for kjøringen.

`antall_feil` i `tiltak_synk` er en egen teller per rad over flere kjøringer. Den styrer `FEILET` → `AVBRUTT`.

### Kafka-produksjon (todo 11)

`main.rs` bruker `KafkaHendelseProducer` både i jobben og i konsumenten. Jobben sender bare når `skal_endres` sier at historikken er endret.

#### Kontrakt for konsumentene

- Topic: `paw.arbeidsmarkedstiltak-beta-v1`, compacted. Topicet er definert i et annet repo.
- Key: `arbeidssoeker_id` som 8 byte big-endian (`model::hendelse::kafka_key`).
- Verdi: JSON `TiltakshistorikkHendelse { historikk }`. `historikk` er deltakelsene som Mulighetsrommet returnerer, med `type`-tag og `norskIdent`.
- Tombstone (verdi `null`) betyr at det ikke finnes historikk for personen lenger. Det sendes når alle deltakelser er borte og når perioden avsluttes.
- Tom `historikk` sendes aldri.
- Endres `arbeidssoeker_id` (identitetsmerge), blir siste verdi på gammel key liggende uten tombstone (orphan). Det er akseptert.
- Samme verdi kan komme to ganger på samme key (se duplikatvindu under).
- Alle meldinger, også tombstones, er signert med ECDSA P-256 (se «Signering»). Headerne er `x-paw-signature` (Base64URL DER) og `x-paw-signing-key-id` (`dev-` eller `prod-paw-tiltak-kafka-adapter-ecdsa-v1`). Signaturen dekker key, `traceparent`, timestamp (CreateTime) og verdi. Den dekker ikke topic, partisjon, offset eller andre headere.

#### Når jobben sender

| Situasjon | Handling |
|---|---|
| Ingen historikk og ingen kontrollrader | Ingenting sendes |
| Mengden `(deltakelse_id, oppdatert_tidspunkt)` er lik kontrollradene | Ingenting sendes, raden går til `FERDIG` |
| Mengden er endret | Ny verdi sendes, kontrollradene erstattes |
| Alle deltakelser er borte | Tombstone sendes, kontrollradene slettes |
| Ny periode | CASCADE har fjernet kontrollradene, så alt sendes på nytt |

Kontrollradene lages med `From<&Deltakelse> for TiltakDeltakelseRow`. Det finnes ingen deduplisering: kommer samme `(deltakelse_id, opphav)` to ganger i responsen, feiler `erstatt` på primærnøkkelen og raden blir `FEILET`.

#### Flyt per arbeidssøker (`synk_arbeidssoeker`)

1. key-gen gir identer og `arbeidssoeker_id`. `None` gir `SynkFeil::ManglerArbeidssoekerId` og `FEILET`.
2. Mulighetsrommet gir historikken.
3. Én DB-transaksjon holdes åpen mens meldingen sendes.
   1. Lås raden i `arbeidssoekere` (`FOR UPDATE`). Ingen rad betyr at perioden er avsluttet, og ingenting sendes.
   2. Les kontrollradene og sjekk `skal_endres`.
   3. `update_resultat(FERDIG)` med `synk_id`-vakt. 0 rader gir rollback, og ingenting sendes. Uendret historikk gir commit her.
   4. Erstatt kontrollradene, eller slett dem når historikken er tom.
   5. Send verdi, eller tombstone når historikken er tom, og vent på leveringsbekreftelse.
   6. Bekreftet levering gir commit. Feil eller timeout gir rollback og `FEILET` i egen transaksjon.

Låsrekkefølgen er alltid `arbeidssoekere` før `tiltak_synk`, både i jobben og i konsumenten (DELETE med CASCADE). Låses `tiltak_synk` først i jobben, kan den gå i deadlock med konsumenten ved periodeslutt. Låsene holdes til meldingen er avgjort. Det eneste duplikatvinduet er at commit feiler etter bekreftet levering. Da sendes samme verdi på samme key ved neste kjøring, noe en compacted topic tåler.

Feil eller timeout etter sending kan bety at meldingen likevel ble levert. Rollback fjerner da kontrollradene for sendingen. Avsluttes perioden før neste kjøring, sender ikke konsumenten tombstone, og verdien blir liggende. Det er akseptert på samme måte som orphans etter identitetsmerge.

#### Konsumenten ved periodeslutt

`PeriodeProcessor::periode_avsluttet` kjøres i HWM-transaksjonen. Den låser raden i `arbeidssoekere` (`select_for_update`) før kontrollradene leses, og venter dermed på en pågående synk. Uten låsen ser konsumenten ikke kontrollrader fra en ucommittet første synk, og tombstone uteblir. Ingen rad gir `Ok(0)`. Har perioden kontrollrader, hentes `arbeidssoeker_id` fra key-gen (`hent`) og tombstone sendes. Slettingen committes først når tombstone er bekreftet. Kafka- eller key-gen-feil ruller tilbake transaksjonen, og meldingen prosesseres på nytt. Er key-gen nede, stopper konsumenten til det går igjen.

#### Producer

`KafkaHendelseProducer` (`src/kafka/producer.rs`) lager en `FutureProducer` med `create_kafka_producer` (`src/kafka/factory.rs`) fra `KafkaConfig::rdkafka_client_config()`. `producer_config` fjerner konsumentinnstillingene og setter `acks=all`, `enable.idempotence=true`, `message.timeout.ms = publiser_timeout`, `queue.buffering.max.kbytes=1024`, `queue.buffering.max.messages=1000`, `linger.ms=0` og `compression.type=lz4`. lz4 er alltid med i librdkafka. zstd krever `zstd`-featuren på rdkafka, som workspace ikke har. `send` venter på leveringen og returnerer `Leveranse { partition, offset }`. Køventetiden er også `publiser_timeout`, så verste fall er omtrent 2 × `publiser_timeout`.

#### Signering

`KafkaHendelseProducer` sender gjennom `paw_kafka::producer::SignedProducer`. rdkafka gir ikke tilgang til librdkafka-interceptors, så interceptorene kjører i en wrapper rundt `FutureProducer`:

1. `TraceparentInterceptor` legger på W3C `traceparent` fra aktiv span hvis headeren mangler.
2. `TimestampInterceptor` setter timestamp (CreateTime) til nå hvis den mangler.
3. `RecordSigner::sign_record` signerer. `SignedProducer` signerer alltid til slutt, så ingen interceptor kan endre recorden etter signeringen. Den underliggende `FutureProducer` er ikke tilgjengelig.

Egne interceptorer implementerer `paw_kafka::producer::RecordInterceptor` og kjedes med tupler, `(A, B)`. Usignert bruk går gjennom `InterceptingProducer`.

- Oppstart: `create_record_signer` leser `PAW_SIGNING_KEY_ID` og `PAW_SIGNING_PRIVATE_KEY_PKCS8_BASE64` fra `signing_config.secret_dir` med `RecordSigner::from_secret_dir_checked`. Appen starter ikke hvis filene mangler, key-id ikke passer med miljøet (`dev-`/`prod-` etter `NAIS_CLUSTER_NAME`), key-id ikke er aktiv i `embedded_keys()` eller den private nøkkelen ikke matcher den registrerte offentlige nøkkelen. Lokalt godtas bare key-id utenfor katalogen og uten `dev-`/`prod-`.
- Per melding: feiler signeringen, sendes ingenting. `SendFeil::Signering` gir rollback og `FEILET`, som andre sendefeil.
- Nøkkelhygiene: `Debug` for `RecordSigner` viser bare `key_id`. Mellomverdier med nøkkelmateriale nullstilles (`Zeroizing`). Meldingen som rdkafka returnerer ved send-feil, kastes, så fnr ikke havner i feil eller logger.
- Lokalt: `just signing-key-local` lager nøkkel i `/tmp/paw-tiltak-kafka-adapter/kafka-signing` (overstyres med `PAW_SIGNING_SECRET_DIR`).

Krav til konsumentene (signaturen alene er ikke nok):

- Knytt key-id til topic. `*-paw-tiltak-kafka-adapter-*` er bare gyldig på `paw.arbeidsmarkedstiltak-beta-v1`. Topic er ikke signert, så en signert record kan ellers flyttes til et annet topic.
- En gammel signert verdi kan publiseres igjen etter en tombstone og gjenopprette fnr i det compactede topicet. Konsumenter bør avvise en record med signert timestamp eldre enn siste kjente på samme key. Skrive-ACL på topicet er hovedforsvaret.
- Stol bare på `traceparent` blant headerne. Andre headere er ikke signert.
- Tom verdi og tombstone gir like signerte bytes. Produceren sender aldri tom verdi.

### Spredning av synk over 12 timer (todo 12, utført)

I prod er det ca. 200 000 arbeidssøkere. Hver arbeidssøker trenger maks 2 synk per døgn, så `synk_interval` blir `PT12H`. Lasten mot Mulighetsrommet skal fordeles jevnt over perioden og ikke komme i topper.

#### Tall

- 200 000 rader over 12 t gir 16 700 per time, 4,6 per sekund og 2 780 per kjøring med `task_interval = PT10M` (72 kjøringer per 12 t).
- Hver rad gir ett kall til key-gen, ett til Mulighetsrommet, DB-arbeid og Kafka-sending ved endring. Radene behandles sekvensielt.
- Med kvote 3 334 per kjøring må én instans bruke under 180 ms per rad for å bli ferdig innen `task_interval`.
- Mulighetsrommet har ingen teknisk rate limit. Kvoten er vår egen beskyttelse.

#### Hvorfor `synk_interval = PT12H` ikke er nok

- Steg 5 tar alle `VENTER` til ingen gjenstår. Det finnes ingen grense per kjøring.
- Ved utrulling har alle radene `sist_kjoert = epoch`. Første kjøring prøver da alle 200 000 i én topp.
- Etterpå er `sist_kjoert` spredt bare over tiden toppen tok. Tok den 3 t, kommer alle 200 000 igjen i løpet av 3 t hvert 12. time.

#### Løsning: dynamisk kvote per kjøring

- Ved start av steg 5: `kvote = max(batch_size, ceil(antall_rader × task_interval / synk_interval × kvote_faktor))` (`SynkConfig::kvote`, `TiltakSynkService::beregn_kvote`). `antall_rader` er antall rader i `tiltak_synk` (`tiltak_synk::count`). Med 200 000 rader og `kvote_faktor = 1.2` blir kvoten 3 334 per kjøring. Minimum `batch_size` hindrer at små tabeller (lokalt, dev) synkes én rad per kjøring.
- `prosesser_ventende(synk_id, kvote, processor)` claimer `min(batch_size, gjenstående kvote)` rader. Gjenstående kvote reduseres med antall claimede rader, også de som feiler. Når kvoten er brukt opp, stopper løkken med `BatchOutcome::KvoteBrukt`, også om det ikke var flere `VENTER`. Feiler beregningen av kvoten, hoppes steg 5 over (`slutt = None`, `kvote = 0`).
- Rader som ikke rakk kvoten, blir stående i `VENTER` uten at `antall_feil` endres. Claim sorterer på `sist_kjoert`, så neste kjøring tar de eldste først.
- Lasten jevner seg ut av seg selv. Med fast takt og FIFO på `sist_kjoert` blir `sist_kjoert` spredt jevnt over omtrent 10 t (12 t / 1,2) etter første runde. Det trengs ikke tilfeldighet eller hashing.
- Ved utrulling tømmes de 200 000 `epoch`-radene over omtrent 10 t, ikke i én topp.
- Nye perioder har `sist_kjoert = epoch` og kommer først i køen. De synkes i neste kjøring.
- `kvote_faktor` over 1 gir slakk for vekst, `FEILET` og nye perioder. Med faktor under 1 vokser køen uten grense.
- Kvoten gjelder per instans. To instanser gir dobbel takt. Prod kjører med én replica til målingene viser behov for mer.
- `frigi_aktive` påvirkes ikke. Kvoten begrenser claim, så det blir ingen ekstra `AKTIV`-rader.

#### Hengende `AKTIV` får egen timeout

Steg 2 (`AKTIV` → `VENTER`) brukte `synk_interval`. Med 12 t ville rader fra en krasjet instans blitt liggende 12 t. `aktiv_timeout = "PT30M"` brukes i stedet, i `Betingelse::StatusEndretFoer`. Den må være mye lengre enn én kjøring. `AVBRUTT` og `FERDIG` → `VENTER` bruker fortsatt `synk_interval`.

#### Forkastede alternativer

| Alternativ | Hvorfor forkastet |
|---|---|
| Hash-bøtter (`hash(periode_id) mod 72`) | Nye perioder venter opptil 12 t, og retry av `FEILET` passer dårlig inn |
| Bare jitter på `sist_kjoert` | Sprer sakte og stopper ikke toppen ved utrulling |
| Fast `maks_per_kjoering` | Må justeres manuelt når antallet endrer seg |
| Samtidighet i batchen nå | Utsatt til målinger viser at én instans ikke rekker kvoten |
| Hendelser fra Komet, Tiltak eller Arena i stedet for polling | Utenfor scope |

#### Observerbarhet

- `paw_tiltak_kafka_adapter_synk_kjoering{type}` (gauge): `kvote` og `varighet_sekunder` for siste kjøring. Kølengden er `paw_tiltak_kafka_adapter_database{type="status_venter"}`. Vokser den over flere kjøringer, eller nærmer varigheten seg `task_interval`, rekker ikke instansen kvoten.
- `BatchResult.kvote` og sluttloggen viser kvoten, varigheten og `slutt = KvoteBrukt` når løkken stoppet på kvoten.
- `eldste_synkronisering_sekunder` blir normalt opptil omtrent 12 t. Varsel i Grafana må settes over det.

### Config

`app_config.toml` (lokal og nais). Tabellen `[synk]` leses inn i `AppConfig.synk: SynkConfig`. Verdier i nais:

```toml
[synk]
aktivert = "${BATCH_AKTIVERT:-false}"   # false slår av hele synk-tasken
task_interval = "${BATCH_TASK_INTERVAL}"
synk_interval = "${BATCH_SYNK_INTERVAL}" # ventetid før FERDIG/AVBRUTT går til VENTER, og perioden kvoten fordeles over
batch_size = 100
batch_grace_time = "PT0S"
request_grace_time = "PT0S"
maks_feil_per_rad = 10
maks_feil_per_kjoering = 10
publiser_timeout = "PT10S"    # leveringstimeout for Kafka (message.timeout.ms)
kvote_faktor = 1.2            # slakk i kvoten per kjøring
aktiv_timeout = "PT30M"       # ventetid før hengende AKTIV går til VENTER
```

Lokalt er `aktivert = true`, `task_interval = "PT5M"`, `synk_interval = "PT15M"`, `batch_size = 10`, begge feilgrensene 3, `kvote_faktor = 1.2` og `aktiv_timeout = "PT5M"`. Testene har `batch_size = 100`, så kvoten blir minst 100 og jobbtestene tar alle `VENTER` i én kjøring.

`aktivert` er `EnvField<bool>` og godtar både `true`/`false` og `"${VAR}"`/`"${VAR:-default}"`. Miljøvariablene `BATCH_*` settes i Nais-manifestet. I dev er `BATCH_TASK_INTERVAL = "PT15M"` og `BATCH_SYNK_INTERVAL = "PT6H"`. Målet for prod er `PT10M` og `PT12H` (se «Spredning av synk over 12 timer»).

Durations leses med `duration::iso8601::deserialize` til `std::time::Duration`, også med `${VAR}`. `SynkConfig::synk_interval_grensed()` gir tidsgrensen `Utc::now() - synk_interval`.

`[kafka]` har `paw_periode_topic` og `paw_arbeidsmarkedstiltak_topic` (`paw.arbeidsmarkedstiltak-beta-v1` i nais, `paw.arbeidsmarkedstiltak-v1` lokalt). Det siste brukes av `KafkaHendelseProducer`.

`signing_config.toml` har `secret_dir` (nais: `/var/run/secrets/kafka-signing`) og `miljoe` (nais: `${NAIS_CLUSTER_NAME}`, lokalt `local`).

Klientconfig ligger i egne filer, som i `kartlegging-api`:

| Fil | Nais |
|---|---|
| `token_client_config.toml` | `token_endpoint = "${NAIS_TOKEN_ENDPOINT}"` |
| `paw_key_gen_client_config.toml` | `url = "http://paw-kafka-key-generator"`, `target_scope = "api://${NAIS_CLUSTER_NAME}.paw.paw-kafka-key-generator/.default"` |
| `mulighetsrommet_client_config.toml` | `url = "http://tiltakshistorikk.team-mulighetsrommet.svc.cluster.local"`, `target_scope = "api://${NAIS_CLUSTER_NAME}.team-mulighetsrommet.tiltakshistorikk/.default"` |

Scope bygges fra `NAIS_CLUSTER_NAME`, som Nais setter. Samme mønster som `tilgangskontroll-v2`. Ingen egne scope-variabler i Nais-manifestet.

### Kodestruktur

- `src/model/dao/tiltak_synk.rs`: spørringer mot `tiltak_synk`. Produksjonskoden bruker `insert_manglende` (steg 1), `update_status_by_betingelse(fra, til, Betingelse, nullstill_feil)`, `update_resultat(periode_id, synk_id, til)`, `select_batch` (claim), `count` (kvote) og `select_status_statistikk` (metrikker). `Betingelse` er `AntallFeilMinst`, `AntallFeilUnder`, `StatusEndretFoer`, `SistKjoertFoer` eller `SynkId`. Tidsgrensen beregnes i Rust (`Utc::now() - synk_interval`). `TiltakSynkRow`, `insert`, `select_by_periode_id` og `count_by_status` ligger også her og brukes foreløpig bare av tester.
- `src/logic/service/tiltak_synk.rs`: `TiltakSynkService` med de spissede overgangene, hver i egen transaksjon: `init_manglende`, `prosesser_feilede` (steg 2, med hengende `AKTIV`, returnerer `Gjenoppretting`), `prosesser_avbrutte` (steg 3), `prosesser_ferdige` (steg 4), `beregn_kvote`, `prosesser_ventende(synk_id, kvote, processor)` (steg 5, batchløkken, returnerer `BatchOutcome`) og `frigi_aktive(synk_id)`.
- `src/logic/batch/process.rs`: `BatchOutcome` (`IngenVentende`, `Stoppet` eller `KvoteBrukt`), `BatchResult`, `trait BatchProcessor` (`process(rows) -> ControlFlow<()>`) og `TiltakshistorikkBatchProcessor`. Callbacken er en trait og ikke en `AsyncFnMut`-closure, fordi futures fra async closures ikke blir `Send` og ikke kan kjøres i `tokio::spawn`. Processoren lages per kjøring og eier tellerne (`synkronisert`, `feilet`, `feil_teller`). `process_row` returnerer et `RowResult`, og `process` teller og sjekker `maks_feil_per_kjoering` per rad. Løkka eier `slutt`, `run` eier `frigitt` og `kvote`, og `resultat(slutt, frigitt, kvote)` setter sammen `BatchResult`.
- `src/logic/batch/tiltak_synk.rs`: `TiltakSynkJobb` med `run(synk_id)` som kjører de fem stegene gjennom `TiltakSynkService` og returnerer `BatchResult`. Jobben lager en ny `TiltakshistorikkBatchProcessor` for steg 5 i hver kjøring, beregner kvoten og måler varigheten.
- `src/kafka/producer.rs`: `trait HendelseProducer` med `send(arbeidssoeker_id, Melding)`, der `Melding` er `Verdi(&TiltakshistorikkHendelse)` eller `Tombstone`. `KafkaHendelseProducer` (over `SignedProducer`), `Leveranse` og `SendFeil`. `src/kafka/factory.rs`: `create_kafka_producer`, `producer_config` og `create_record_signer`. `HendelseProducer` er eneste test-søm mot Kafka. Testene bruker `TestProducer` (`tests/support/producer.rs`), som registrerer meldingene, kan feile (`feilende()`) og kan slette ulåste perioder under sending.
- `src/model/hendelse.rs`: `TiltakshistorikkHendelse` (JSON, camelCase) med `payload()` og `kafka_key(arbeidssoeker_id)`. `Debug` viser bare antall deltakelser. `From<TiltakshistorikkV1Response>` lager hendelsen.
- `src/model/dao/tiltak_deltakelse.rs`: `TiltakDeltakelseRow`, `select_by_periode_id`, `erstatt(periode_id, rader)` (DELETE og så INSERT med `UNNEST`) og `count`.
- `src/logic/batch/endring.rs`: `skal_endres(lagret, historikk)` sammenligner mengdene med `HashSet` (rød sone, skrevet av utvikleren). Enkeltrader lages med `From<&Deltakelse> for TiltakDeltakelseRow` i `tiltak_deltakelse.rs`.
- `src/logic/process/periode.rs`: `PeriodeProcessor` med `HendelseProducer` og `PawKeyGenClient`. Periodeslutt går gjennom `periode_avsluttet`, som låser, sletter og sender tombstone.
- `domain/mulighetsrommet`: `Deltakelse::id()` og `oppdatert_tidspunkt()`. `norsk_ident` er `NorskIdent` med maskert `Debug`, og `Debug` for `TiltakshistorikkV1Request` viser bare antall identer.
- `src/logic/batch/task.rs`: interval-løkke som kaller `run`. Første kjøring skjer etter ett helt `task_interval`, ikke ved oppstart. Er `aktivert = false`, logger tasken det og gjør ingenting.
- `tests/support/`: felles testhjelpere (testdata, SQL for å opprette og lese rader, mocks for key-gen og Mulighetsrommet, config). Integrasjonstestene i `tests/batch`, `tests/logic` og `tests/model` kompileres som moduler under `tests/support/test_kafka_producer.rs`.
- `src/config.rs`, `main.rs`: config, `texas_client`, klienter og task i `tokio::select!`.

### Observerbarhet

Navn følger prefikset i kildekoden (`paw_tiltak_kafka_adapter_`). I tillegg kommer Kafka-konsumentmetrikkene.

- `paw_tiltak_kafka_adapter_tiltakshistorikk_total{resultat}` (counter, `src/logic/metrics/tiltak_synk.rs`). `resultat` er `synkronisert`, `feilet`, `avbrutt`, `publisert` eller `uendret`. `process_row` øker `synkronisert` og `feilet` når statusoppdateringen traff en rad. Steg 2 øker `avbrutt` med antall rader som gikk til `AVBRUTT`. `synk_arbeidssoeker` øker `publisert` etter commit og `uendret` når `skal_endres` er usann.
- `paw_tiltak_kafka_adapter_synk_kjoering{type}` (gauge, `src/logic/metrics/tiltak_synk.rs`): `kvote` og `varighet_sekunder` for siste kjøring.
- `paw_tiltak_kafka_adapter_database{type}` (gauge, `src/logic/metrics/database.rs`), oppdatert i `metrics_task`. `arbeidssoekere_total` kommer fra `arbeidssoeker::count` og `deltakelser_total` fra `tiltak_deltakelse::count`. De andre verdiene kommer fra én spørring, `tiltak_synk::select_status_statistikk` (`GROUP BY status`), og `SynkStatistikk::fra_rader` regner dem ut:
  - `status_venter`, `status_aktiv`, `status_ferdig`, `status_feilet`, `status_avbrutt`: antall rader per status. Statuser uten rader får 0.
  - `eldste_synkronisering_sekunder`: `now - MIN(sist_kjoert)` over alle rader, 0 når tabellen er tom. Nye rader har `epoch` og gir høy verdi til første kjøring.
  - `vedvarende_feil`: rader med `antall_feil >= 5` (`VEDVARENDE_FEIL_GRENSE`). Varsel i Grafana settes opp utenfor repoet.
- `#[instrument(skip_all)]` uten felt i spans. Ingen fnr i logger eller spans. Logg aldri payload.
- `PawKeyGenClientError::UnknownStatus` har bare HTTP-status. Responsbodyen fra key-gen kan inneholde fnr og logges ikke.

### Nais

- `gcp.sqlInstances` (Postgres), `kafka.pool`, `azure.application.enabled: true` (gir `NAIS_TOKEN_ENDPOINT`)
- `accessPolicy.outbound`: `paw-kafka-key-generator` og `team-mulighetsrommet/tiltakshistorikk`.
- `isReady` er alltid `true` (`AppState` uten DB- eller konsumentsjekk). Rebalance-handleren setter bare `isAlive`. Status for database og konsument i `isReady` gjenstår.
- `replicas.max: 1` i dev. Samtidighet mellom instanser testes med testcontainers.
- Ingen CPU-limits. Mål minnebruken og juster fra 32Mi.
- Scope via `NAIS_CLUSTER_NAME` i klientconfig (se Config). Inbound-regler hos key-gen og Mulighetsrommet er lagt inn i dev.
- `filesFrom` monterer secret `dev-paw-tiltak-kafka-adapter` med signeringsnøkkelen på `/var/run/secrets/kafka-signing`.
- Vurder DB-audit-logging fordi tabellen lagrer fnr. Ikke konfigurert i `nais-dev.yaml` ennå. Eksisterende audit-logging skal ikke slås av.

## 🔴 Rød sone: forstå dette grundig

- SQL for claim (`FOR UPDATE SKIP LOCKED` med `t.status = 'VENTER'`-vakt), gjenoppretting og statusoppdatering med `synk_id`-vakt (samtidighet mellom instanser)
- Stoppbetingelsen i batchløkken
- Avbruddslogikken (feilteller per kjøring og `AVBRUTT` per rad)
- Transaksjonen rundt Kafka-sendingen i steg 5
- Tombstone i konsumenten ved periodeslutt
- `skal_endres`, som avgjør hva som sendes
- Kvoten i batchløkken (todo 12), som styrer lasten mot Mulighetsrommet. Implementert av assistenten, utvikleren reviewer.
- Signering (todo 13): at `SignedProducer` alltid signerer sist, sjekken av nøkkelen mot katalogen ved oppstart og fail closed ved signeringsfeil. Implementert av assistenten etter eksplisitt beskjed, utvikleren reviewer.

Assistenten implementerte SQL for samtidighet og avbruddslogikken. Utvikleren reviewer. I todo 11 skrev utvikleren `skal_endres`. Assistenten implementerte låsen i `periode_avsluttet` og transaksjonen i `synk_arbeidssoeker` etter eksplisitt beskjed. Utvikleren reviewer.

Grønn sone: domenemodell, klient, migrasjoner, Nais, config, metrikk-boilerplate, `RecordInterceptor`-traiten og timestamp/traceparent-interceptorene.

## Teststrategi

- `domain/mulighetsrommet`: serde-tester på eksempel-JSON for alle tre deltakelsestyper og for `Ukjent`.
- `lib/mulighetsrommet_client`: mockito, `token_client_stub`, statuskoder 200/401/403/5xx.
- Konsument (mangler for Avro-flyten): aktiv periode oppretter rad i `arbeidssoekere`, gjentatt melding er idempotent, og avsluttet periode sletter begge rader.
- Periodeslutt (`tests/logic/periodeslutt.rs`, `periode_avsluttet`): uten kontrollrader sendes ingenting, med kontrollrader sendes tombstone, sendefeil ruller tilbake, periodeslutt venter på låsen til en pågående synk, og periodeslutt under første synk (ucommittede kontrollrader) sender tombstone.
- DAO med testcontainers-Postgres (`tests/model/tiltak_synk_dao.rs`):
  - init oppretter rader for perioder uten synk-rad, rører ikke eksisterende rader og er idempotent.
  - feilet: `antall_feil` 9 → `VENTER` med telleren urørt, 10 → `AVBRUTT`. `AKTIV` eldre enn 2 timer → `VENTER`, nyere står.
  - avbrutt og ferdig: eldre enn 2 timer → `VENTER` med `antall_feil = 0`, nyere står.
  - claim: grensen respekteres (grense 3 i testen), bare `VENTER` tas, to samtidige claims gir disjunkte sett. En claim mens en annen instans holder ucommittet claim blokkerer ikke og får de resterende ledige radene.
  - resultat: ok setter `FERDIG`, `sist_kjoert` og `antall_feil = 0`. Feil øker `antall_feil`. Feil `synk_id` gir 0 rader.
  - frigi: bare `AKTIV`-rader med egen `synk_id` går til `VENTER`.
  - statistikk: grupperer per status, teller `antall_feil >= 5` og finner eldste `sist_kjoert`.
- Service (`tests/logic/tiltak_synk_service.rs`): init, steg 2–4, resultat og frigi gjennom `TiltakSynkService`. Hengende `AKTIV` eldre enn `aktiv_timeout` (1 t mot 30 min) går til `VENTER`.
- Batchløkke (`tests/logic/tiltak_synk_service.rs`, `prosesser_ventende`): stopper når claim gir 0 rader, når alle `VENTER` er låst av en annen instans, og når processoren ber om stopp. Kvoten stopper løkken (`[10, 5]` med kvote 15), resten står i `VENTER`, og de eldste `sist_kjoert` tas først med urørt `antall_feil`.
- Kvote (`src/config.rs`, enhetstester): 200 000 rader gir 3 334, avrunding oppover og minst `batch_size`.
- Metrikker: enhetstester av `SynkStatistikk::fra_rader` (tom tabell, summering og eldste synkronisering).
- Jobb med testcontainers og mockito (`tests/batch/tiltak_synk_batch.rs`): hele kjøringen fra init til `FERDIG`, 401/403/5xx gir `FEILET`, slettet periode under kjøring, og kjøringen stopper ved feil nummer 10 med resten av batchen tilbake i `VENTER`. Publisering: første synk publiserer og lagrer kontrollrader, ingen historikk sender ingenting, andre synk uten endring publiserer ikke, endret tidspunkt publiserer, sendefeil gir `FEILET` uten kontrollrader, og alt borte gir tombstone og sletter kontrollradene.
- `TestProducer` sletter bare ulåste perioder (`FOR UPDATE SKIP LOCKED`). En DELETE som venter på raden jobben har låst, gir vranglås mellom Rust og Postgres, og testen henger.
- Kontrollrader (`tests/model/tiltak_deltakelse_dao.rs`): `erstatt` og `select` rundtur, `erstatt` med tom liste sletter, og CASCADE når arbeidssøkeren slettes.
- Kafka (enhetstester): `kafka_key` er 8 byte big-endian, payload har `historikk`, `Debug` viser ikke innhold, og `producer_config` fjerner konsumentinnstillinger.
- Signering (`lib/paw_kafka`): interceptorer i rekkefølge, timestamp og traceparent overskrives ikke, `SignedProducer` gir records som `RecordVerifier` godtar (med og uten traceparent, tombstone, egne interceptorer), endring etter signering gir `SignatureMismatch`, og uten timestamp sendes ingenting (`tests/signed_producer.rs`). Signeren avviser nøkkel som ikke matcher, ukjent eller tilbakekalt key-id, feil miljø og manglende secret (`signer.rs`). I appen: `create_record_signer` feiler uten secret og med ukjent miljø.
- `skal_endres` (`src/logic/batch/endring.rs`): enhetstester for mengdesammenligningen.
- Del aldri en statisk `PgPool` mellom flere `#[tokio::test]`.

## Todos (rekkefølge = commits, hver kan deployes)

1. `domain-mulighetsrommet`: Utført.
2. `lib-mulighetsrommet-client`: Utført.
3. `db-oppsett`: Utført.
4. `periode-konsument`: Utført.
5. `tiltak-synk-repo`: Utført.
6. `synk-jobb`: Utført.
7. `skip-locked-claim`: Utført.
8. `opprydding`: Utført.
9. `metrikker`: Utført.
10. `nais-config`: Utført.
11. `kafka-produksjon`: utført. Deloppgaver:
    1. Fiks global tracing i tester: utført (OTEL fjernet fra testene).
    2. Fjern responsbody fra `PawKeyGenClientError`: utført.
    3. Masker fnr i `Debug` (`NorskIdent`, `TiltakshistorikkV1Request`): utført.
    4. Migrasjon og DAO for `tiltak_deltakelse`: utført. `arbeidssoeker_id` lagres ikke (se Kafka-produksjon).
    5. `TiltakshistorikkHendelse`, `kafka_key`, `From<&Deltakelse> for TiltakDeltakelseRow` og `Deltakelse`-accessorer: utført. 🔴 `skal_endres`: utført av utvikleren.
    6. `KafkaHendelseProducer`, `HendelseProducer` og `publiser_timeout`: utført, ikke testet mot ekte Kafka.
    7. Flyten i steg 5: utført. Én transaksjon med `FOR UPDATE` på `arbeidssoekere` først, `update_resultat(FERDIG)` før send, og tombstone ved tom historikk.
    8. Tombstone i konsumenten: utført. `periode_avsluttet` låser `arbeidssoekere` før kontrollradene leses.
    9. Oppdater denne fila: utført.
12. `spredning`: utført (se «Spredning av synk over 12 timer»). Deloppgaver:
    1. Config: `kvote_faktor = 1.2` og `aktiv_timeout = "PT30M"` i `SynkConfig` (lokalt og i nais). `synk_interval = "PT12H"` er målet for prod (dev: `PT6H`). Lokalt beholdes korte intervaller. Utført.
    2. `aktiv_timeout` i steg 2 for hengende `AKTIV`, med servicetest: utført.
    3. 🔴 Kvote i `prosesser_ventende`: regn ut kvoten fra antall rader, claim `min(batch_size, rest)` og `BatchOutcome::KvoteBrukt`. Tester: kvoten stopper løkken, resten står i `VENTER` med urørt `antall_feil`, eldste `sist_kjoert` tas først, og kvoten er minst `batch_size`. Utført av assistenten etter eksplisitt beskjed, utvikleren reviewer.
    4. Metrikker for varighet og kvote per kjøring (kølengde finnes i `status_venter`), og `kvote` i `BatchResult` og sluttloggen: utført.
    5. Oppdater denne fila: utført.
13. `signering`: utført (se «Signering»). Commits: nøkler i katalogen, `RecordInterceptor` og `InterceptingProducer`, 🔴 `SignedProducer` og sjekk av signeren, 🔴 signering i adapteren, oppdatering av denne fila.

## Åpne punkter

- Synk styres av `BATCH_AKTIVERT` i Nais-manifestet (`true` i dev). Mangler variabelen, er synk av.
- Før publisering slås på i prod (utenfor dette repoet): deklarative ACL-er på topicet, retention og compaction-lag (`delete.retention.ms`) slik at tombstones og gamle verdier med fnr faktisk forsvinner, håndtering av adressebeskyttelse, og pgaudit. Read-ACL begrenses fordi topicet har fnr.
- Mål minnebruken med producer (limit 32Mi).
- `isReady` mangler sjekk av database og konsument (se Nais).
- Konsumenttester for Avro-flyten mangler (se Teststrategi).
- Todo 12: mål varighet per kjøring og kølengde i prod før samtidighet eller flere replicas vurderes.
- Signering i prod: opprett secret med `prod-paw-tiltak-kafka-adapter-ecdsa-v1` og `filesFrom` i prod-manifestet. Lag plan for rotasjon (ny key-id, `revoked_key!` for den gamle).
- Signering: sjekk i topic-definisjonen at topicet bruker CreateTime. Med LogAppendTime feiler alle signaturer uten at noe stopper. Kjør `RecordVerifier` mot topicet i dev før prod.
- Dette er en betaversjon. Sikkerhetsgjennomgangen er utsatt og gjøres før prod.
