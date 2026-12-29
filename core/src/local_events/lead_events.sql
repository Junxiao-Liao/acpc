SELECT payload
FROM session_events
WHERE logical_session_id = ?1
    AND seq <= ?2
    AND (
        kind <> 'orchestration_update'
        OR json_extract(payload, '$.session_id') = ?1
        OR json_extract(payload, '$.update.sessionUpdate') IN ('subagent_update', 'research_update')
        OR json_extract(payload, '$.update.senderSessionId') = ?1
    )
ORDER BY seq ASC
