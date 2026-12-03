CREATE TABLE tiltak_deltakelse (
    periode_id UUID NOT NULL REFERENCES arbeidssoekere (periode_id) ON DELETE CASCADE,
    deltakelse_id VARCHAR(100) NOT NULL,
    oppdatert_tidspunkt VARCHAR(50) NOT NULL,
    PRIMARY KEY (periode_id, deltakelse_id)
);
