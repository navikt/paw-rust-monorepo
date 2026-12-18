# Plan
Denne planen beskriver endring i hvordan ledighet blir utledet i applikasjonen.

## Nåværende logikk
Beskrivelse av nåværende hendelsedrevet logikk.

### Datamodell
Informasjon om ledighet lagres i `kartlegginger`-tabellen. Det er én rad for hver rad i `perioder`-tabellen.

```sql
CREATE TABLE kartlegginger
(
    periode_id         UUID PRIMARY KEY,      -- ID for hvilken periode raden hører til - refererer til perioder.id
    arbeidssoeker_id   BIGINT       NOT NULL, -- ID for hvilken arbeidssøker raden hører til
    arbeidssoeker_fra  TIMESTAMP(6) NOT NULL, -- Samme som `perioder.startet_tidspunkt` for tilhørende periode
    arbeidssoeker_til  TIMESTAMP(6),          -- Samme som `perioder.avsluttet_tidspunkt` for tilhørende periode - kan være `null`
    arbeidsledig_fra   TIMESTAMP(6),          -- Dette er et utledet tidspunkt - se logikk i avsnittet under
    inserted_timestamp TIMESTAMP(6) NOT NULL,
    updated_timestamp  TIMESTAMP(6),
    CONSTRAINT arbeidssoeker_id_fk FOREIGN KEY (arbeidssoeker_id) REFERENCES arbeidssoekere (id)
);
```

### Utleding av arbeidsledig_fra
Utledingen er hendelsedrevet og krever at alle relevante hendelser er blitt konsumert fra offset 0 fra de Kafka-topics som inneholder disse.

#### Mottar ny periode-hendelse
* Om det ikke finnes noen rad i `kartlegginger`-tabellen for periode så opprettes den.
* Om det finnes en tidligere rad tilhørende samme arbeidssøker hvor `kartlegginger.arbeidssoeker_til` er mindre en 14 dager siden `kartlegginger.arbeidssoeker_fra` for den nye raden så kopieres `kartlegginger.arbeidsledig_fra` fra den tidligere raden til den nye.

#### Motta ny bekreftelse-hendelse

* Om `bekreftelser.har_jobbet` er `true` så settes `kartlegginger.arbeidsledig_fra` til `bekreftelser.gjelder_fra`. Om `bekreftelser.har_jobbet` er `false`
og `kartlegginger.arbeidsledig_fra` er `null` så settes `kartlegginger.arbeidsledig_fra` til `bekreftelser.gjelder_fra`.

## Ønsket logikk
Beskrivelse av ønsket hendelsedrevet og skedulert logikk.

### Datamodell
Informasjon om ledighet lagres i `ledighet`-tabellen. Det er én rad for hver arbeidssøker som har en aktiv periode. Når periode avsluttes så slettes raden fra tabellen.

```sql
CREATE TABLE ledighet
(
    arbeidssoeker_id         BIGINT PRIMARY KEY,    -- ID til gjeldende arbeidssøker
    periode_id               UUID NOT NULL,         -- ID til aktiv periode
    periode_startet          TIMESTAMP(6) NOT NULL, -- Nåværende periode har vært aktiv siden
    arbeidssoeker_siden      TIMESTAMP(6),          -- Har vært arbeidssøker sammenhengende siden
    ikke_jobbet_siden        TIMESTAMP(6),          -- Person har bekreftet å ikke ha jobbet siden
    siste_bekreftelse_levert TIMESTAMP(6),          -- Tidspunkt for når siste bekreftelse ble levert
    inserted_timestamp       TIMESTAMP(6) NOT NULL,
    updated_timestamp        TIMESTAMP(6),
    CONSTRAINT arbeidssoeker_id_fk FOREIGN KEY (arbeidssoeker_id) REFERENCES arbeidssoekere (id),
    CONSTRAINT periode_id_fk FOREIGN KEY (periode_id) REFERENCES perioder (id),
);
```

For å ha kontroll på skedulerte jobber så benyttes en `ledighet_task`-tabell hvor jobbene reserverer rader de jobber på slik at andre jobber ikke behandler de samme rader.

```sql
CREATE TABLE ledighet_task
(
    arbeidssoeker_id BIGINT PRIMARY KEY,
    task_id          UUID NOT NULL,
    task_status      VARCHAR(20) NOT NULL,
    task_timestamp   TIMESTAMP(6) NOT NULL,
    CONSTRAINT arbeidssoeker_id_fk FOREIGN KEY (arbeidssoeker_id) REFERENCES arbeidssoekere (id)
);
```

### Hendelser
Endre hendelsesmottak til ikke å gjøre utfylling av `ledighet`-tabellen.

#### Mottar ny periode-hendelse
* Om det er en "periode startet"-hendelse og det ikke finnes noen rad i `ledighet`-tabellen for periode så opprettes den. Om det finnes en tidligere rad tilhørende samme arbeidssøker
så slettes den og så opprettes en ny rad med ny data.
* Om det er en "periode avsluttet"-hendelse så slettes raden i `ledighet`-tabellen (alle rader for tilhørende `arbeidssoeker_id`).

#### Motta ny bekreftelse-hendelse
* Om det finnes en rad i `ledighet`-tabellen og er innenfor tidsrommet til perioden så oppdateres `ledighet.siste_bekreftelse_levert`.

### Skedulert jobb
* Jobben baserer seg på synk-jobben som er implementert i `tiltak-kafka-adapter`.
* Jobben behandler en batch på X antall rader om gangen, sånn at flere instanser av applikasjonen sammen kan jobbe seg igjennom det totale antall rader som skal behandles.
* Jobben vedlikeholder radene i `ledighet`-tabellen ved å oppdatere feltene `ledighet.arbeidssoeker_siden` og `ledighet.ikke_jobbet_siden`.

#### Ledighet-rader uten arbeidssoeker_siden satt
* Finner alle perioder tilhørende arbeidssøker og setter `ledighet.arbeidssoeker_siden` til den eldste `perioder.startet_tidspunkt` så lenge det er mindre enn 14 dager mellom
`perioder.avsluttet_tidspunkt` og `perioder.startet_tidspunkt` for etterfølgende perioder.

#### Ledighet-rader uten ikke_jobbet_siden satt
* Finner alle bekreftelser tilhørende arbeidssøker og setter `ledighet.ikke_jobbet_siden` til den eldste bekreftelsen hvor `bekreftelser.har_jobbet` er `true`.
* Om alle `bekreftelser.har_jobbet` er `false` så settes `ledighet.ikke_jobbet_siden` til `ledighet.arbeidssoeker_siden`.
