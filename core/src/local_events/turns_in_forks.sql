SELECT forks.logical_session_id, COUNT(*)
FROM sessions AS forks
JOIN session_events AS prompts
    ON prompts.logical_session_id = forks.parent_session_id
    AND prompts.seq <= forks.fork_seq
WHERE prompts.kind = 'prompt_submitted'
    AND COALESCE(json_extract(prompts.payload, '$.steered'), 0) = 0
GROUP BY forks.logical_session_id
