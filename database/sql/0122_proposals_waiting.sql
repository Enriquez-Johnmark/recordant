-- The proposed Facts someone still has to look at, in two views (Q5, W14.15):
-- so that a list of Documents asks for each Version once, and not once for
-- each of its proposals. What `proposals_to_check` gives stays the same.

SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

-- Waiting, and said by no Fact recorded from the same Version already.
CREATE VIEW proposals_waiting WITH (security_invoker = true) AS
SELECT p.company_id, p.id, p.version_id, p.page, p.said, p.proposed_at
FROM fact_proposals p
WHERE p.state = 'waiting'
  AND NOT EXISTS (
      SELECT 1 FROM fact_sources o
      JOIN facts f ON f.company_id = o.company_id AND f.id = o.fact_id
      WHERE o.company_id = p.company_id AND o.version_id = p.version_id
        AND f.held_until IS NULL AND f.emptied_at IS NULL
        AND lower(f.name) = lower(p.said ->> 'name') AND f.kind = p.said ->> 'kind'
        AND f.valid_from IS NOT DISTINCT FROM (p.said ->> 'from')::date
        AND CASE f.kind WHEN 'text' THEN f.text_value
                        WHEN 'date' THEN f.date_value::text
                        WHEN 'amount' THEN f.currency || round(f.amount_value, 2)::text
                        ELSE trim_scale(f.number_value)::text END
            = CASE f.kind WHEN 'amount' THEN (p.said ->> 'currency') || (p.said ->> 'value')
                          ELSE p.said ->> 'value' END);
GRANT SELECT ON proposals_waiting TO recordant_app;

CREATE OR REPLACE VIEW proposals_to_check WITH (security_invoker = true) AS
SELECT p.company_id, p.id, p.version_id, v.document_id, v.number, p.page, p.said, p.proposed_at
FROM proposals_waiting p
JOIN versions v ON v.company_id = p.company_id AND v.id = p.version_id
JOIN version_states s ON s.company_id = p.company_id AND s.version_id = p.version_id
    AND s.state = 'official' AND s.trashed_at IS NULL;
