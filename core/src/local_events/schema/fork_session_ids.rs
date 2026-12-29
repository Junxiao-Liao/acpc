use crate::db::MigrationStep;

const LIST_EARLIER_IDS: &str = "CREATE TEMP TABLE earlier_ids_of_forks AS
WITH RECURSIVE ancestors (fork, lead) AS (
    SELECT logical_session_id, parent_session_id
    FROM sessions
    WHERE parent_session_id IS NOT NULL
    UNION
    SELECT ancestors.fork, sessions.parent_session_id
    FROM ancestors
    JOIN sessions ON sessions.logical_session_id = ancestors.lead
    WHERE sessions.parent_session_id IS NOT NULL
)
SELECT fork, lead FROM ancestors
UNION
SELECT events.logical_session_id, json_extract(events.payload, '$.session_id')
FROM session_events AS events
JOIN sessions ON sessions.logical_session_id = events.logical_session_id
WHERE sessions.parent_session_id IS NOT NULL
    AND events.kind = 'orchestration_update'
    AND json_extract(events.payload, '$.update.tier') = 'lead'
    AND json_extract(events.payload, '$.session_id') <> events.logical_session_id
    AND json_extract(events.payload, '$.session_id') NOT LIKE 'research:%'";

const NAME_THE_FORK_AS_SESSION: &str = "UPDATE session_events
SET payload = json_set(payload, '$.session_id', logical_session_id)
WHERE kind = 'orchestration_update'
    AND logical_session_id IN (SELECT fork FROM earlier_ids_of_forks)
    AND (logical_session_id, json_extract(payload, '$.session_id'))
        IN (SELECT fork, lead FROM earlier_ids_of_forks)";

const NAME_THE_FORK_AS_PARENT: &str = "UPDATE session_events
SET payload = json_set(payload, '$.update.parent_session_id', logical_session_id)
WHERE kind = 'orchestration_update'
    AND logical_session_id IN (SELECT fork FROM earlier_ids_of_forks)
    AND (logical_session_id, json_extract(payload, '$.update.parent_session_id'))
        IN (SELECT fork, lead FROM earlier_ids_of_forks)";

const NAME_THE_FORK_AS_SENDER: &str = "UPDATE session_events
SET payload = json_set(payload, '$.update.senderSessionId', logical_session_id)
WHERE kind = 'orchestration_update'
    AND logical_session_id IN (SELECT fork FROM earlier_ids_of_forks)
    AND (logical_session_id, json_extract(payload, '$.update.senderSessionId'))
        IN (SELECT fork, lead FROM earlier_ids_of_forks)";

const NAME_THE_FORK_AS_RECIPIENT: &str = "UPDATE session_events
SET payload = json_set(payload, '$.update.recipientSessionId', logical_session_id)
WHERE kind = 'orchestration_update'
    AND logical_session_id IN (SELECT fork FROM earlier_ids_of_forks)
    AND (logical_session_id, json_extract(payload, '$.update.recipientSessionId'))
        IN (SELECT fork, lead FROM earlier_ids_of_forks)";

const FORGET_CHECKPOINTS_OF_FORKS: &str = "DELETE FROM session_history_checkpoints
WHERE logical_session_id IN (SELECT fork FROM earlier_ids_of_forks)";

pub(super) const MIGRATE_V12_TO_V13: MigrationStep = MigrationStep {
    from_version: 12,
    ddl: &[],
    legacy_columns: &[],
    backfills: &[
        LIST_EARLIER_IDS,
        NAME_THE_FORK_AS_SESSION,
        NAME_THE_FORK_AS_PARENT,
        NAME_THE_FORK_AS_SENDER,
        NAME_THE_FORK_AS_RECIPIENT,
        FORGET_CHECKPOINTS_OF_FORKS,
        "DROP TABLE earlier_ids_of_forks",
    ],
};
