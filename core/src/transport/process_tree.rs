use process_wrap::tokio::{ChildWrapper, CommandWrap};

#[cfg(unix)]
pub(crate) fn own_process_tree(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
pub(crate) fn own_process_tree(wrapped: &mut CommandWrap) {
    use process_wrap::tokio::{CreationFlags, JobObject};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
    wrapped.wrap(JobObject);
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn own_process_tree(_wrapped: &mut CommandWrap) {}

#[cfg(unix)]
pub(crate) fn request_termination(child: &dyn ChildWrapper) -> bool {
    use tokio::signal::unix::SignalKind;

    child.signal(SignalKind::terminate().as_raw_value()).is_ok()
}

#[cfg(not(unix))]
pub(crate) fn request_termination(_child: &dyn ChildWrapper) -> bool {
    false
}
