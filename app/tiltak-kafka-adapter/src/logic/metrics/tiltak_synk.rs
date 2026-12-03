use prometheus::{GaugeVec, IntCounterVec, register_gauge_vec, register_int_counter_vec};
use std::sync::LazyLock;
use std::time::Duration;

static KJOERING_GAUGE: LazyLock<GaugeVec> = LazyLock::new(|| {
    register_gauge_vec!(
        "paw_tiltak_kafka_adapter_synk_kjoering",
        "Siste kjøring av synkroniseringsjobben",
        &["type"]
    )
    .expect("Failed to register paw_tiltak_kafka_adapter_synk_kjoering gauge")
});

pub fn registrer_kvote(kvote: i64) {
    KJOERING_GAUGE
        .with_label_values(&["kvote"])
        .set(kvote as f64);
}

pub fn registrer_varighet(varighet: Duration) {
    KJOERING_GAUGE
        .with_label_values(&["varighet_sekunder"])
        .set(varighet.as_secs_f64());
}

static TILTAKSHISTORIKK_COUNTER: LazyLock<IntCounterVec> = LazyLock::new(|| {
    register_int_counter_vec!(
        "paw_tiltak_kafka_adapter_tiltakshistorikk_total",
        "Antall synkroniseringer av tiltakshistorikk per resultat",
        &["resultat"]
    )
    .expect("Failed to register paw_tiltak_kafka_adapter_tiltakshistorikk_total counter")
});

pub fn registrer_synkronisert() {
    TILTAKSHISTORIKK_COUNTER
        .with_label_values(&["synkronisert"])
        .inc();
}

pub fn registrer_feilet() {
    TILTAKSHISTORIKK_COUNTER
        .with_label_values(&["feilet"])
        .inc();
}

pub fn registrer_avbrutt(antall: u64) {
    TILTAKSHISTORIKK_COUNTER
        .with_label_values(&["avbrutt"])
        .inc_by(antall);
}

pub fn registrer_publisert() {
    TILTAKSHISTORIKK_COUNTER
        .with_label_values(&["publisert"])
        .inc();
}

pub fn registrer_uendret() {
    TILTAKSHISTORIKK_COUNTER
        .with_label_values(&["uendret"])
        .inc();
}
