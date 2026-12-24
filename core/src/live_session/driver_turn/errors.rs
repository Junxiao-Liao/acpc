pub(crate) fn is_fatal_driver_error(error: &anyhow::Error) -> bool {
    crate::driver_error::is_fatal_driver_error(error)
}
