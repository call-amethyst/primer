-- Keep previously private content out of the team discussion.
ALTER TABLE match_notes RENAME TO legacy_match_notes;
