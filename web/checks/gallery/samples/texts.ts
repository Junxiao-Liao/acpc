export const LONG_TITLE =
  'Find out why the nightly import drops rows whose station code changed between two runs, and add a check for it'

export const REPAIR_ANSWER = `The import compared station codes **after** trimming but stored them **before** trimming, so a code with a trailing space never matched its own row on the next run. Those rows were counted as removed.

### What changed

- \`import/stations.rs\` trims once, right where a line is parsed.
- The comparison now works on the parsed value, so both sides see the same text.
- A renamed station is written as a change of its row, not as a removal and a new row.

\`\`\`rust
fn parse_station(line: &str) -> Result<Station, ParseError> {
    let (code, name) = line.split_once(';').ok_or(ParseError::MissingSeparator)?;
    let code = code.trim();
    if code.is_empty() {
        return Err(ParseError::EmptyCode);
    }
    Ok(Station {
        code: code.to_owned(),
        name: name.trim().to_owned(),
    })
}
\`\`\`

### Rows per run

| Run | Rows read | Kept before | Kept now | Missing |
| --- | ---: | ---: | ---: | ---: |
| 12 December | 48,210 | 48,133 | 48,210 | 0 |
| 13 December | 48,226 | 48,149 | 48,226 | 0 |
| 14 December | 48,231 | 48,150 | 48,231 | 0 |

> The 81 rows lost on 14 December are still in the raw files. Running the import again for that day brings them back.

1. Run \`cargo run --bin import -- --day 2026-12-14\`.
2. Compare the count with the last line of the table.
3. Remove the old backup once the numbers agree.

- [x] Trim once while parsing
- [x] Add a check with a changed code
- [ ] Run the import again for the three days

See the [notes on station codes](https://example.test/notes/station-codes) for the full list of renamed stations.`

export const FAILING_OUTPUT = `running 3 tests
test import::keeps_unchanged_rows ... ok
test import::reports_missing_separator ... ok
test import::renamed_station_keeps_its_row ... FAILED

failures:

---- import::renamed_station_keeps_its_row stdout ----
thread 'import::renamed_station_keeps_its_row' panicked at tests/import.rs:41:5:
assertion \`left == right\` failed
  left: 48150
 right: 48231

test result: FAILED. 2 passed; 1 failed; 0 ignored; finished in 0.42s`

export const OLD_PARSER = `fn parse_station(line: &str) -> Option<Station> {
    let (code, name) = line.split_once(';')?;
    Some(Station {
        code: code.to_owned(),
        name: name.trim().to_owned(),
    })
}`

export const NEW_PARSER = `fn parse_station(line: &str) -> Result<Station, ParseError> {
    let (code, name) = line.split_once(';').ok_or(ParseError::MissingSeparator)?;
    let code = code.trim();
    if code.is_empty() {
        return Err(ParseError::EmptyCode);
    }
    Ok(Station {
        code: code.to_owned(),
        name: name.trim().to_owned(),
    })
}`

export const PARSER_CHANGE = `-fn parse_station(line: &str) -> Option<Station> {
-    let (code, name) = line.split_once(';')?;
-    Some(Station {
+fn parse_station(line: &str) -> Result<Station, ParseError> {
+    let (code, name) = line.split_once(';').ok_or(ParseError::MissingSeparator)?;
+    let code = code.trim();
+    if code.is_empty() {
+        return Err(ParseError::EmptyCode);
+    }
+    Ok(Station {
         code: code.to_owned(),
         name: name.trim().to_owned(),
     })`

export const LONG_COMMAND = `rsync --archive --compress --delete --itemize-changes --exclude 'target/' --exclude '.git/' ./import/ reports@build.example.test:/srv/import/releases/2026-12-16/ && ssh reports@build.example.test 'ln -sfn /srv/import/releases/2026-12-16 /srv/import/current && systemctl --user restart import-nightly.timer'`

export const LONG_ANSWER = `This is the whole job. It stops at the first day that fails and writes one line per day.

\`\`\`bash
#!/usr/bin/env bash
set -euo pipefail

IMPORT="$HOME/import/current/import"
LOG="$HOME/import/log/$(date +%F).log"

day_before() {
  date --date "$1 days ago" +%F
}

run_step() {
  local name="$1"
  shift
  if "$@" >>"$LOG" 2>&1; then
    printf 'ok      %s\\n' "$name"
  else
    printf 'failed  %s, see %s\\n' "$name" "$LOG"
    exit 1
  fi
}

main() {
  run_step 'day 14' "$IMPORT" --day "$(day_before 14)"
  run_step 'day 13' "$IMPORT" --day "$(day_before 13)"
  run_step 'day 12' "$IMPORT" --day "$(day_before 12)"
  run_step 'day 11' "$IMPORT" --day "$(day_before 11)"
  run_step 'day 10' "$IMPORT" --day "$(day_before 10)"
  run_step 'day 9' "$IMPORT" --day "$(day_before 9)"
  run_step 'day 8' "$IMPORT" --day "$(day_before 8)"
  run_step 'day 7' "$IMPORT" --day "$(day_before 7)"
  run_step 'day 6' "$IMPORT" --day "$(day_before 6)"
  run_step 'day 5' "$IMPORT" --day "$(day_before 5)"
  run_step 'day 4' "$IMPORT" --day "$(day_before 4)"
  run_step 'day 3' "$IMPORT" --day "$(day_before 3)"
  run_step 'day 2' "$IMPORT" --day "$(day_before 2)"
  run_step 'day 1' "$IMPORT" --day "$(day_before 1)"
  run_step 'compare' "$IMPORT" compare --last 14
}

main "$@"
\`\`\`

Put it next to the timer and make it executable.`
