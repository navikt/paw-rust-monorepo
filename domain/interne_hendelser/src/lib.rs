pub mod arbeidssoeker_id_flettet_inn;
pub mod automatisk_id_merge_ikke_mulig;
pub mod avsluttet;
pub mod avvist;
pub mod avvist_stopp_av_periode;
mod hendelse;
pub mod identiteter;
pub mod identitetsnummer_sammenslaatt;
pub mod opplysninger_om_arbeidssoeker_mottatt;
pub mod startet;
pub mod vo;

pub use arbeidssoeker_id_flettet_inn::{
    ARBEIDSSOEKER_ID_FLETTET_INN, ArbeidssoekerIdFlettetInn, Kilde,
};
pub use automatisk_id_merge_ikke_mulig::{
    AUTOMATISK_ID_MERGE_IKKE_MULIG, Alias, AutomatiskIdMergeIkkeMulig, PeriodeRad,
};
pub use avsluttet::{AVSLUTTET_HENDELSE_TYPE, Avsluttet};
pub use avvist::{AVVIST_HENDELSE_TYPE, Avvist};
pub use avvist_stopp_av_periode::{AVVIST_STOPP_AV_PERIODE_HENDELSE_TYPE, AvvistStoppAvPeriode};
pub use hendelse::Hendelse;
pub use identitetsnummer_sammenslaatt::{
    IDENTITETSNUMMER_SAMMENSLAATT_HENDELSE_TYPE, IdentitetsnummerSammenslaatt,
};
pub use opplysninger_om_arbeidssoeker_mottatt::{
    OPPLYSNINGER_OM_ARBEIDSSOEKER_HENDELSE_TYPE, OpplysningerOmArbeidssoekerMottatt,
};
pub use startet::{STARTET_HENDELSE_TYPE, Startet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "hendelseType")]
pub enum InterneHendelser {
    #[serde(rename = "intern.v1.startet")]
    Startet(Startet),
    #[serde(rename = "intern.v1.avsluttet")]
    Avsluttet(Avsluttet),
    #[serde(rename = "intern.v1.avvist")]
    Avvist(Avvist),
    #[serde(rename = "intent.v1.avvist_stopp_av_periode")]
    AvvistStoppAvPeriode(AvvistStoppAvPeriode),
    #[serde(rename = "intern.v1.arbeidssoeker_id_flettet_inn")]
    ArbeidssoekerIdFlettetInn(ArbeidssoekerIdFlettetInn),
    #[serde(rename = "intern.v1.automatisk_id_merge_ikke_mulig")]
    AutomatiskIdMergeIkkeMulig(AutomatiskIdMergeIkkeMulig),
    #[serde(rename = "intern.v1.identitetsnummer_sammenslaatt")]
    IdentitetsnummerSammenslaatt(IdentitetsnummerSammenslaatt),
    #[serde(rename = "intern.v1.opplysninger_om_arbeidssoeker")]
    OpplysningerOmArbeidssoekerMottatt(OpplysningerOmArbeidssoekerMottatt),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_startet_event() {
        let json = r#"{
            "hendelseType": "intern.v1.startet",
            "hendelseId": "123e4567-e89b-12d3-a456-426614174000",
            "id": 42,
            "identitetsnummer": "12345678901",
            "metadata": {
                "tidspunkt": 1770897349.3057878,
                "utfoertAv": {
                    "type": "SYSTEM",
                    "id": "test-system"
                },
                "kilde": "test-kilde",
                "aarsak": "test-aarsak"
            },
            "opplysninger": []
        }"#;

        let hendelse: InterneHendelser =
            serde_json::from_str(json).expect("Failed to deserialize startet event");

        match hendelse {
            InterneHendelser::Startet(startet) => {
                assert_eq!(startet.id, 42);
                assert_eq!(startet.identitetsnummer, "12345678901");
                assert_eq!(startet.metadata.kilde, "test-kilde");
                assert_eq!(startet.metadata.aarsak, "test-aarsak");
                assert!(startet.opplysninger.is_empty());
            }
            _ => panic!("Expected Startet variant"),
        }
    }

    #[test]
    fn test_timestamp_roundtrip() {
        let json = r#"{
            "hendelseType": "intern.v1.startet",
            "hendelseId": "123e4567-e89b-12d3-a456-426614174000",
            "id": 42,
            "identitetsnummer": "12345678901",
            "metadata": {
                "tidspunkt": 1770897349.999999,
                "utfoertAv": {
                    "type": "SYSTEM",
                    "id": "test-system"
                },
                "kilde": "test-kilde",
                "aarsak": "test-aarsak"
            },
            "opplysninger": []
        }"#;

        let hendelse: InterneHendelser = serde_json::from_str(json).expect("Failed to deserialize");

        let serialized = serde_json::to_string(&hendelse).expect("Failed to serialize");
        let deserialized: InterneHendelser =
            serde_json::from_str(&serialized).expect("Failed to deserialize again");

        assert_eq!(hendelse, deserialized);
    }

    #[test]
    fn test_deserialize_timestamp_as_milliseconds() {
        let json = r#"{
            "hendelseType": "intern.v1.startet",
            "hendelseId": "123e4567-e89b-12d3-a456-426614174000",
            "id": 42,
            "identitetsnummer": "12345678901",
            "metadata": {
                "tidspunkt": 1770897349999,
                "utfoertAv": {
                    "type": "SYSTEM",
                    "id": "test-system"
                },
                "kilde": "test-kilde",
                "aarsak": "test-aarsak"
            },
            "opplysninger": []
        }"#;

        let hendelse: InterneHendelser =
            serde_json::from_str(json).expect("Failed to deserialize milliseconds timestamp");

        match hendelse {
            InterneHendelser::Startet(startet) => {
                assert_eq!(startet.id, 42);
                assert_eq!(startet.metadata.tidspunkt.unix_timestamp(), 1770897349);
                assert_eq!(
                    startet
                        .metadata
                        .tidspunkt
                        .unix_timestamp_nanos()
                        .div_euclid(1_000_000),
                    1770897349999
                );
            }
            _ => panic!("Expected Startet variant"),
        }
    }

    #[test]
    fn avsluttet_med_aarsaksinformasjon_fra_kotlin() {
        let json = r#"{
            "hendelseId": "af52f6f9-ebd5-4cd3-eeb4-3aefdecd7b12",
            "id": 139682,
            "identitetsnummer": "45419942222",
            "metadata": {
                "tidspunkt": 1780358119.801662,
                "utfoertAv": {"type": "SYSTEM", "id": "x", "sikkerhetsnivaa": null},
                "kilde": "x",
                "aarsak": "x",
                "tidspunktFraKilde": null
            },
            "opplysninger": [],
            "periodeId": "12b794c9-2d77-484f-8117-589a0d413566",
            "kalkulertAarsak": "Udefinert",
            "aarsaksInformasjon": {"aarsak": "SVARTE_NEI_I_BEKREFTELSE", "regelEvalResultat": "IKKE_RELEVANT"},
            "hendelseType": "intern.v1.avsluttet"
        }"#;
        let InterneHendelser::Avsluttet(avsluttet) = serde_json::from_str(json).unwrap() else {
            panic!("forventet Avsluttet");
        };
        assert_eq!(
            avsluttet.aarsaks_informasjon,
            Some(vo::Aarsaksinformasjon {
                aarsak: vo::AvsluttetAarsakType::SvarteNeiIBekreftelse,
                regel_eval_resultat: vo::RegelEvalResultat::IkkeRelevant,
            })
        );
        let ny_verdi = json.replace("SVARTE_NEI_I_BEKREFTELSE", "NY_AARSAK");
        let InterneHendelser::Avsluttet(avsluttet) = serde_json::from_str(&ny_verdi).unwrap()
        else {
            panic!("forventet Avsluttet");
        };
        assert_eq!(
            avsluttet.aarsaks_informasjon.unwrap().aarsak,
            vo::AvsluttetAarsakType::UkjentVerdi
        );
    }
}
