ALTER TABLE tiltak_deltakelse
    DROP CONSTRAINT tiltak_deltakelse_pkey,
    ALTER COLUMN deltakelse_id TYPE UUID USING deltakelse_id::uuid,
    ALTER COLUMN oppdatert_tidspunkt TYPE TIMESTAMP(6) USING oppdatert_tidspunkt::timestamp(6),
    ADD COLUMN opphav VARCHAR(20) NOT NULL,
    ADD PRIMARY KEY (periode_id, deltakelse_id, opphav);
