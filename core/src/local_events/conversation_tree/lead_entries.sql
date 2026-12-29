SELECT seq, payload
FROM session_events
WHERE logical_session_id = ?1
    AND seq BETWEEN ?2 AND ?3
    AND (
        kind IN (
            'agent_update',
            'permission_requested',
            'permission_resolved',
            'elicitation_requested',
            'elicitation_resolved'
        )
        OR (
            kind = 'orchestration_update'
            AND json_extract(payload, '$.session_id') = ?1
            AND json_extract(payload, '$.update.sessionUpdate') IN (
                'agent_message',
                'agent_message_chunk',
                'agent_thought',
                'agent_thought_chunk',
                'tool_call',
                'tool_call_update',
                'tool_call_content_chunk',
                'session_message'
            )
        )
    )
ORDER BY seq ASC
