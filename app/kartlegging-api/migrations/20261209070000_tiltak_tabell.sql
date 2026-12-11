CREATE TABLE tiltak
(
    id                  UUID PRIMARY KEY,
    arbeidssoeker_id    BIGINT       NOT NULL,
    identitetsnummer    VARCHAR(20)  NOT NULL,
    tittel              TEXT         NOT NULL,
    type                VARCHAR(255) NOT NULL,
    status              VARCHAR(255) NOT NULL,
    opphav              VARCHAR(20)  NOT NULL,
    start_dato          DATE,
    slutt_dato          DATE,
    opprettet_tidspunkt TIMESTAMP(6) NOT NULL,
    oppdatert_tidspunkt TIMESTAMP(6) NOT NULL,
    inserted_timestamp  TIMESTAMP(6) NOT NULL,
    updated_timestamp   TIMESTAMP(6)
);

CREATE INDEX tiltak_arbeidssoeker_id_idx ON tiltak (arbeidssoeker_id);
CREATE INDEX tiltak_identitetsnummer_idx ON tiltak (identitetsnummer);
CREATE INDEX tiltak_status_idx ON tiltak (status);
CREATE INDEX tiltak_opphav_idx ON tiltak (opphav);
CREATE INDEX tiltak_slutt_dato_idx ON tiltak (slutt_dato);
