use rust_i18n::t;

use crate::strings::overlays;

pub(crate) fn time_ago(earlier_ms: i64) -> String {
    let now = std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_millis();
    let earlier = u128::try_from(earlier_ms).unwrap_or_default();
    let minutes = now.saturating_sub(earlier) / 60_000;
    match (minutes, minutes / 60, minutes / (24 * 60)) {
        (0, _, _) => t!(overlays::JUST_NOW),
        (minutes, 0, _) => t!(overlays::MINUTES_AGO, count = minutes),
        (_, hours, 0) => t!(overlays::HOURS_AGO, count = hours),
        (_, _, days) => t!(overlays::DAYS_AGO, count = days),
    }
    .into_owned()
}
