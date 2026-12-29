use jiff::{Timestamp, ZonedDateTime};

const TIME_TODAY: &str = "%H:%M";
const TIME_ON_ANOTHER_DAY: &str = "%a %H:%M";

pub(crate) fn clock_time(unix_ms: i64) -> String {
    let now = ZonedDateTime::now();
    let time = Timestamp::from_millisecond(unix_ms).map_or_else(
        |_| now.clone(),
        |time| time.to_zoned_datetime(now.time_zone().clone()),
    );
    let format = if time.date() == now.date() {
        TIME_TODAY
    } else {
        TIME_ON_ANOTHER_DAY
    };
    time.strftime(format).to_string()
}
