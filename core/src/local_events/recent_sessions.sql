SELECT
    sessions.logical_session_id,
    sessions.cwd,
    sessions.created_at_ms,
    (
        SELECT payload FROM session_events
        WHERE logical_session_id = sessions.logical_session_id
            AND kind = 'prompt_submitted'
        ORDER BY seq ASC LIMIT 1
    ),
    (
        SELECT payload FROM session_events
        WHERE logical_session_id = sessions.logical_session_id
            AND kind = 'harness_bound'
        ORDER BY seq DESC LIMIT 1
    ),
    sessions.last_activity_ms
FROM sessions
ORDER BY sessions.created_at_ms DESC, sessions.logical_session_id DESC
LIMIT 100
