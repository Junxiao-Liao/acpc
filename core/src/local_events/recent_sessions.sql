SELECT
    recent.logical_session_id,
    recent.cwd,
    recent.created_at_ms,
    recent.last_activity_ms,
    (
        SELECT payload FROM session_events
        WHERE logical_session_id = recent.logical_session_id
            AND kind = 'prompt_submitted'
        ORDER BY seq ASC LIMIT 1
    ),
    (
        SELECT payload FROM session_events
        WHERE logical_session_id = recent.logical_session_id
            AND kind = 'harness_bound'
        ORDER BY seq DESC LIMIT 1
    )
FROM (
    SELECT logical_session_id, cwd, created_at_ms, last_activity_ms FROM sessions
    ORDER BY last_activity_ms DESC, created_at_ms DESC, logical_session_id DESC
    LIMIT 100
) AS recent
ORDER BY recent.last_activity_ms DESC, recent.created_at_ms DESC, recent.logical_session_id DESC
