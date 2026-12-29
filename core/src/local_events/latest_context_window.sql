SELECT json_extract(payload, '$.update.size')
FROM session_events
WHERE logical_session_id = ?1
    AND seq <= ?2
    AND kind IN ('agent_update', 'orchestration_update')
    AND payload LIKE '%"sessionUpdate":"usage_update"%'
    AND COALESCE(json_extract(payload, '$.session_id'), ?1) = ?1
ORDER BY seq DESC
LIMIT 1
