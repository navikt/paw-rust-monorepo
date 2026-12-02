use paw_kafka::topics::Topic;
use sqlx::PgConnection;

use crate::features::innlesing::metadata::payload::Meldingstype;
use crate::features::innlesing::metadata::record_metadata_id::RecordMetadataId;
use crate::features::regler::{
    alvorlighet::{Alvorlighet, Utfall},
    batch::BatchRad,
    funn::{Avvik, Vurdering},
    nivaa::Nivaa,
    oppslag::{Sett, hent_melding},
    regel::{Regel, VurderFuture},
    regel_katalog::RegelId,
    regelversjon::Regelversjon,
};

const ULIKT_STARTTIDSPUNKT: Utfall = Utfall {
    kode: 1,
    alvorlighet: Alvorlighet::Kritisk,
};

const TILLATT_TIDSAVVIK_MS: i64 = 1_000;

pub struct PeriodeStartetLikFoerste;

impl Regel for PeriodeStartetLikFoerste {
    fn id(&self) -> RegelId {
        RegelId::PeriodeStartetLikFoerste
    }

    fn versjon(&self) -> Regelversjon {
        Regelversjon::new(1)
    }

    fn nivaa(&self) -> Nivaa {
        Nivaa::Periode
    }

    fn kontekst_typer(&self) -> &'static [Meldingstype] {
        crate::features::regler::nivaa::PERIODE_KONTEKST
    }

    fn topics(&self) -> &'static [Topic] {
        &[Topic::Periode]
    }

    fn vurder<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        rad: &'a BatchRad,
        sett: &'a Sett<'a>,
    ) -> VurderFuture<'a> {
        Box::pin(async move {
            let melding = hent_melding(conn, rad.record_metadata_id).await?;
            if melding.meldingstype != Some(Meldingstype::PeriodeStartet) {
                return Ok(Vurdering::IkkeRelevant);
            }
            let Some(periode_id) = melding.periode_id else {
                return Ok(Vurdering::IkkeRelevant);
            };

            let periode_topic_id = sett.topic_id(&Topic::Periode);
            let original: Option<(RecordMetadataId, Option<i64>)> = sqlx::query_as(
                "SELECT foerste.id,
                        abs(naa.utfoert_tidspunkt_ms - foerste.utfoert_tidspunkt_ms)
                 FROM record_metadata naa
                 JOIN record_metadata foerste
                   ON foerste.periode_id = naa.periode_id
                  AND foerste.meldingstype = $2
                  AND foerste.topic_id = naa.topic_id
                  AND foerste.record_partition = naa.record_partition
                  AND foerste.record_offset < naa.record_offset
                 WHERE naa.id = $1
                   AND naa.periode_id = $3
                   AND foerste.record_offset <= $4
                 ORDER BY foerste.record_offset
                 LIMIT 1",
            )
            .bind(rad.record_metadata_id)
            .bind(Meldingstype::PeriodeStartet)
            .bind(periode_id)
            .bind(sett.siste_offset(periode_topic_id))
            .fetch_optional(conn)
            .await?;

            let Some((original_melding, Some(tidsavvik_ms))) = original else {
                return Ok(Vurdering::IkkeRelevant);
            };
            if tidsavvik_ms <= TILLATT_TIDSAVVIK_MS {
                return Ok(Vurdering::IkkeRelevant);
            }

            let avvik = Avvik::ny(ULIKT_STARTTIDSPUNKT)
                .med_melding(original_melding)
                .med_detalj("tidsavvik_ms", tidsavvik_ms);
            Ok(Vurdering::Feil(avvik))
        })
    }
}
