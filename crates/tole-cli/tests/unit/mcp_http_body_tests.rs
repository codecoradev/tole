use super::{collect_body_bounded, BodyError};
use hyper::body::{Body, Frame};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

/// Yields one data frame, then errors or stalls forever.
struct Broken {
    sent: bool,
    stall: bool,
}
impl Body for Broken {
    type Data = hyper::body::Bytes;
    type Error = std::io::Error;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if !self.sent {
            self.sent = true;
            return Poll::Ready(Some(Ok(Frame::data(hyper::body::Bytes::from("{\"par")))));
        }
        if self.stall {
            Poll::Pending
        } else {
            Poll::Ready(Some(Err(std::io::Error::other("reset"))))
        }
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
}

#[test]
fn read_error_is_rejected_not_empty() {
    let r = rt().block_on(collect_body_bounded(
        Broken {
            sent: false,
            stall: false,
        },
        Duration::from_secs(5),
        1024,
    ));
    assert_eq!(
        r,
        Err(BodyError::Unreadable),
        "a body read error must reject"
    );
}

#[test]
fn read_timeout_is_rejected_not_empty() {
    let r = rt().block_on(collect_body_bounded(
        Broken {
            sent: false,
            stall: true,
        },
        Duration::from_millis(50),
        1024,
    ));
    assert_eq!(
        r,
        Err(BodyError::Unreadable),
        "a body read timeout must reject"
    );
}

#[test]
fn complete_body_is_returned() {
    let r = rt().block_on(collect_body_bounded(
        http_body_util::Full::new(hyper::body::Bytes::from("ok")),
        Duration::from_secs(5),
        1024,
    ));
    assert_eq!(r.unwrap().as_ref(), b"ok");
}

#[test]
fn a_body_over_the_ceiling_is_rejected_while_streaming() {
    let big = hyper::body::Bytes::from(vec![b'x'; 2048]);
    let r = rt().block_on(collect_body_bounded(
        http_body_util::Full::new(big),
        Duration::from_secs(5),
        1024,
    ));
    assert_eq!(r, Err(BodyError::TooLarge));
    // Exactly at the ceiling is fine.
    let exact = hyper::body::Bytes::from(vec![b'x'; 1024]);
    let r = rt().block_on(collect_body_bounded(
        http_body_util::Full::new(exact),
        Duration::from_secs(5),
        1024,
    ));
    assert_eq!(r.unwrap().len(), 1024);
}
