# PAW Kafka Viewer

Applikasjon som kan lese og vise meldinger fra Kafka-topics.

* Det er mulig å hente meldinger fra flere topics samtidig.
* Det er mulig å velge partisjon, offset og antall meldinger som skal hentes.
* Det er mulig å lese de siste meldingene i hver partisjon («Fra slutten»). Antallet styres av «Maks treff per topic». Compacted topics kan gi færre meldinger, fordi offsetene har hull.
* Det er mulig å søke etter spesifikke meldinger basert på OTEL trace-id eller innhold i melding ved hjelp av regex.
* Høyre kolonne viser low og high watermark for alle partisjoner i valgte topics. Kolonnen er skjult som standard og åpnes med knappen «Vis offset». Når den er åpen, oppdateres den ved hvert søk. Valget lagres i query-parameteret `offsets=vis`, og «Skjul» lukker kolonnen igjen.
