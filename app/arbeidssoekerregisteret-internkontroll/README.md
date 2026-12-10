> **KI-generert plan.** Dette er et arbeidsutkast basert på samtalen og en gjennomgang av kodebasen. Åpne spørsmål må avklares før de blir krav til løsningen.

# Internkontroll for arbeidssøkerregisteret

Arbeidssøkerregisteret er kilde for vedtak og beslutninger i Nav. Internkontroll skal oppdage integritetsavvik og gjøre det mulig å undersøke hva som skjedde i en meldingskjede. Kafka-topicene er kilden til sannhet for registeret.

Målet omfatter signaturvalidering, funn knyttet til traces og kontroll av forventede meldingsflyter. Opplysninger må kunne dokumenteres i klagesaker i minst ti år, trolig lenger. Nøyaktig oppbevaringstid og hva dokumentasjonsgrunnlaget skal inneholde, må avklares.

## Status i dag

Internkontroll abonnerer på åtte topics: perioder, opplysninger, profilering, på-vegne-av, bekreftelser, hendelseslogg, bekreftelseshendelseslogg og egenvurdering. Appen fletter meldinger fra topicene og bruker HWM til å følge framdriften per topic-partisjon. Meldingsprosessoren lagrer foreløpig ikke observasjoner eller integritetsfunn.

Modulen `paw_kafka::signing` kan validere en Kafka-melding uten å endre den. Den skiller mellom manglende signatur, ukjent nøkkel, ugyldig signatur og teknisk feil. Modulen har offentlige nøkler for historisk validering. En gyldig signatur viser ikke i seg selv at nøkkelen var tillatt på meldingens offset; den vurderingen ligger hos den som bruker modulen.

## Signeringskrav

Signering ble innført etter at topicene allerede inneholdt usignerte meldinger. Vi setter derfor et tidspunkt per topic i koden, fra og med når alle meldinger må være signert. Tidspunktet settes først når vi har sett at alle produsentene på topicet signerer. Endringen spores i git, og et krav fjernes aldri.

Kravet sammenlignes med effektiv stream time for topic-partisjonen: det høyeste av meldingens tidsstempel og stream time før meldingen. En tilbakedatert melding kan dermed ikke unngå kravet så lenge partisjonen har sett en melding etter tidspunktet.

Meldinger uten signatur før tidspunktet er historisk usignerte og ikke et avvik. Meldinger uten signatur etter tidspunktet flagges. En signert melding valideres uansett tidspunkt, og en ugyldig signatur er alltid et funn.

En partisjon uten lagret stream time, eller som har vært stille siden før tidspunktet, kan godta en tilbakedatert melding uten signatur. Vi aksepterer dette.

## Traces og funn

Alle meldinger forventes å ha trace-kontekst. Manglende eller ugyldig `traceparent` er et mistenkelig funn. Signaturfunn skal alltid kunne identifiseres med topic, partisjon og offset, også når trace mangler.

Internkontroll skal kunne flagge en trace når en melding i kjeden har ugyldig signatur. Trace-ID-en på en melding med ugyldig signatur er ikke verifisert. En kobling til trace basert på denne ID-en må derfor merkes som usikker, slik at en ugyldig melding ikke kan utgi seg for å tilhøre en annen trace uten at dette synes i funnet.

Hvordan funn knyttes til traces, og hvordan meldinger uten gyldig trace-kontekst følges opp, må beskrives nærmere før dette bygges.

## Kontekstuell validering

Vi har prosesser med kjent meldingsflyt: forventede meldingstyper, rekkefølge og forsinkelse mellom dem. En separat, asynkron jobb skal jevnlig vurdere åpne traces. Den skal kunne oppdage både at A har inntruffet uten forventet B innen en frist, og at B har inntruffet uten forventet A.

Vi starter med én konkret prosess. Regelen må angi hvilke meldinger som hører sammen, hva som avslutter en trace, hvilke forsinkelser som er tillatt, og når et mulig avvik blir et funn. Vurderingen må ta høyde for at meldinger fra ulike topics kan observeres i en annen rekkefølge enn den forventede prosessrekkefølgen.

## Lagring og dokumentasjon

Postgres er utgangspunktet for HWM, stream time, åpne traces, funn og data som den asynkrone kontrollen må slå opp. Med flere titalls millioner meldinger i året og minst ti års dokumentasjonsbehov bør vi ikke uten videre lagre hele historikken med rå payload i aktive Postgres-tabeller.

Kompakte observasjoner kan støtte søk og kontroll, men de er ikke alene nok til å etterprøve hva en melding inneholdt i en klagesak. Vi må avklare hvor originalt meldingsinnhold bevares, hvordan det knyttes til observasjoner og funn, og hvordan det kan hentes fram etter at Kafka-retention er utløpt. Et mulig framtidig skille er aktive og søkbare data i Postgres, med lukkede traces og dokumentasjonsgrunnlag i GCP buckets.

Arkivering kan legges til senere, men lagringsmodellen må gjøre det mulig å finne igjen en melding via topic, partisjon og offset. Før data fjernes fra Postgres, må arkivkopien være skrevet og kontrollert. En bucket-skriving inngår ikke i HWM-transaksjonen; arkiveringsprosessen må derfor tåle krasj og gjentakelser.

For at signaturer skal kunne etterprøves over tid, må vi bevare det som trengs for å gjenskape de signerte bytesene, sammen med den relevante offentlige nøkkelen. Kravene til bevaring av payload, nøkkel, tidspunkt og headere må fastsettes før vi velger arkivformat. Oppbevaringstid, tilgang og gjenfinning må avklares ut fra dokumentasjonsbehovet.

## Kan internkontroll erstatte kafka-topic-backup?

Dette er et åpent spørsmål. Dagens `kafka-topic-backup` lagrer Kafka-payload, nøkkel, tidspunkt og headere i Postgres, men abonnerer på tre topics. Internkontroll leser åtte. Backupen gjør dessuten headere om til et JSON-objekt; det bevarer ikke nødvendigvis dupliserte headere eller de opprinnelige header-bytesene.

Før internkontroll eventuelt erstatter backupen, må vi avklare hvilke topics som inngår i dokumentasjonsgrunnlaget, hvilke meldingsdata som må bevares i opprinnelig form, og hvordan vi kontrollerer at arkivet er komplett og kan brukes i klagesaker. En erstatter må være verifisert mot disse kravene før backupen kan tas ut av drift.

## Foreslått rekkefølge

1. Lagre stream time per topic-partisjon og sett signeringskravet per topic i koden.
2. Valider hver melding mot signeringskravet og lagre resultat og funn i HWM-transaksjonen. Test særlig meldinger like før og etter tidspunktet, tilbakedaterte meldinger, ufullstendige headere, omstart og replay.
3. Lagre trace-observasjoner og marker manglende eller ugyldig trace-kontekst.
4. Beskriv og prøv ut én regel for en kjent meldingsflyt. Kjør vurderingen asynkront over åpne traces.
5. Fastsett dokumentasjons- og oppbevaringskrav. Vurder deretter arkivering av lukkede traces og om internkontroll kan overta oppgaven til `kafka-topic-backup`.

## Visualisering

Appen har en enkel nettside under `/stats`, med nøkkeltall øverst og fanene Oversikt, Funn, Signatur, Trace og Innsyn. Siden lages på serveren med Maud, som escaper all tekst og sjekker HTML-syntaksen ved kompilering. Siden virker uten JavaScript. Et lite eget skript, `static/oppdater.js`, henter nye tall hvert 30. sekund fra `/stats/fragment/…`. Siden viser ikke `periode_id` eller `arbeidssoeker_id`, og derfor logges bare visning av hele siden. Skal vi vise sensitive data, må de ligge bak egne endepunkter med detaljert logging.

Bare Nav-ansatte i teamets AD-gruppe får tilgang. Nais begrenser hvem som får token, Wonderwall logger inn brukeren, og appen validerer tokenet og avviser systemtokens. Når appen bygges med featuren `local`, kjører siden uten innlogging: `cargo run --no-default-features --features local`.

## Innsyn

Fanen Innsyn lager uttrekk av alt registeret har om en person, for eksempel når personen ber om innsyn etter personvernforordningen artikkel 15. Du oppgir identitetsnummeret og laster ned én zip-fil med `hendelser.json`, `bekreftelser.json` og `profileringer.json`.

Uttrekket leser bare fra fire topics: hendelsesloggen, bekreftelser, profileringer og egenvurderinger. Koden ligger i `src/features/innsyn`, med ett steg per fil og én enkel SQL-spørring mot én tabell per steg:

0. Topicnavn til topic-ID (`topics.rs`).
1. Identitetsnummer til arbeidssøker-ID-er (`arbeidssoeker_ider.rs`).
2. Arbeidssøker-ID til identitetsnumre (`identitetsnumre.rs`), også fra sammenslåingshendelser (`sammenslaainger.rs`). `person.rs` gjentar steg 1 og 2 til det ikke kommer nye.
3. Identitetsnummer til periode-ID-er, fra startet-hendelsene (`perioder.rs`).
4. Arbeidssøker-ID til hendelser (`hendelser.rs`).
5. Periode-ID til bekreftelser (`bekreftelser.rs`).
6. Periode-ID til profileringer (`profileringer.rs`). Appen lagrer ikke innholdet i profileringer.
7. Periode-ID til egenvurderinger (`egenvurderinger.rs`).
8. Partisjon og offset til profileringen, hentet fra Kafka (`kafka_henting.rs`). Gir Kafka en annen offset enn den vi ba om, stopper uttrekket.
9. Profileringen kontrolleres mot periode-ID-en før den tas med (`profilering_kontroll.rs`).

Innholdet i hendelser, bekreftelser og egenvurderinger hentes fra `kafka_record` i `innhold.rs`. Identitetsnumrene, arbeidssøker-ID-ene og periode-ID-ene stegene fant, står øverst i hver fil, så du kan kontrollere dem. Alle feil stopper hele uttrekket, så du får aldri en fil som mangler noe.

Du oppgir også en årsak, for eksempel en Jira-sak eller et saksnummer. Uttrekket trenger ikke gjelde en innsynsbegjæring. Appen skriver hvert uttrekk til sporingsloggen (`audit.nais`) med NAV-identen din, identitetsnummeret og meldingen «Uttrekk av data: <årsak>» før den henter noe. Feiler sporingsloggen, stopper uttrekket med en feilside.

Årsaken står i meldingsfeltet i sporingsloggen, som ikke skal inneholde personopplysninger. Appen avviser derfor årsaker som er tomme, lengre enn 200 tegn, har kontrolltegn eller har 11 sifre på rad (`aarsak.rs`). Identitetsnummeret sendes med POST og står ikke i URL-en, filnavnet eller applikasjonsloggen.

Kjente begrensninger:

- Søk med personens gjeldende identitetsnummer. Appen lagrer en sammenslåing på arbeidssøker-ID-en personen ble flyttet til. Et søk på et identitetsnummer fra den gamle ID-en finner derfor ikke den nye.
- Meldinger med innhold som ikke kunne leses ved innlesing, har ingen arbeidssøker-ID eller periode-ID og kommer ikke med.

## Grenser for integritetskontrollen

En gyldig signatur bekrefter de signerte delene av en observert melding mot en kjent offentlig nøkkel. Den beviser ikke alene at nøkkelen var tillatt på dette tidspunktet, at alle forventede meldinger ble produsert, eller at hele topic-historikken er bevart. Slike påstander krever egne regler og kontroller.

## Åpne spørsmål

- Hvilke av de åtte topicene må inngå i det varige dokumentasjonsgrunnlaget?
- Må dokumentasjonen bevare alle originale meldingsbytes og headere, eller finnes det andre godkjente kilder for deler av innholdet?
- Hvor lenge skal data bevares utover minst ti år, og hvordan skal historiske data kunne gjenfinnes i en klagesak?
- Hvordan avgjør vi om en signeringsnøkkel var tillatt på en gitt topic-partisjon og offset?
- Hvilken kjent meldingsflyt skal være den første vi kontrollerer?
- Hvilke krav må være oppfylt før internkontroll eventuelt kan erstatte `kafka-topic-backup`?
