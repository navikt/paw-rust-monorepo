-- Innsyn slår opp personer på identitetsnummer. Delvis indeks: bare
-- hendelsesloggen og periodetopicet har identitetsnummer.
-- Rulles tilbake med: DROP INDEX record_metadata_identitetsnummer;
CREATE INDEX record_metadata_identitetsnummer ON record_metadata (identitetsnummer)
    WHERE identitetsnummer IS NOT NULL;
