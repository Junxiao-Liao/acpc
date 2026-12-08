SELECT logical_session_id, cwd, created_at_ms
FROM sessions
ORDER BY created_at_ms DESC, logical_session_id DESC
LIMIT 100
