CREATE TABLE tiltak_deltakelse
(
    periode_id          UUID         NOT NULL REFERENCES arbeidssoekere (periode_id) ON DELETE CASCADE,
    deltakelse_id       UUID         NOT NULL,
    oppdatert_tidspunkt TIMESTAMP(6) NOT NULL,
    opphav              VARCHAR(20)  NOT NULL,
    PRIMARY KEY (periode_id, deltakelse_id, opphav)
);
