//! The browser demo has no installation identity, storage or reporting transport.

pub(crate) fn begin(_: web_time::Instant) {}

pub(crate) fn configure(_: bool) {}

pub(crate) fn allowed() -> bool {
    false
}

pub(crate) fn activity() {}

pub(crate) fn first_frame() -> bool {
    false
}
