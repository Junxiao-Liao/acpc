SELECT
    listed.logical_session_id,
    listed.cwd,
    listed.created_at_ms,
    listed.last_activity_ms,
    (
        SELECT substr(json_extract(payload, '$.text'), 1, 1000) FROM session_events
        WHERE logical_session_id = listed.logical_session_id
            AND kind = 'prompt_submitted'
        ORDER BY seq ASC LIMIT 1
    ),
    (
        SELECT payload FROM session_events
        WHERE logical_session_id = listed.logical_session_id
            AND kind = 'harness_bound'
        ORDER BY seq DESC LIMIT 1
    )
FROM sessions AS listed
ORDER BY listed.last_activity_ms DESC, listed.created_at_ms DESC, listed.logical_session_id DESC
