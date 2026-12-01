//! Per-peer prioritized send queue.

use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
    time::Duration,
};

use tokio::sync::Notify;

use crate::proto::{priority_of, Frame, Priority};

const HIGH_CAP: usize = 4096;
const AUDIO_CAP: usize = 24;
const VIDEO_CAP: usize = 4;
const BULK_CAP: usize = 16;

#[derive(Default)]
struct Queues {
    high: VecDeque<Frame>,
    audio: VecDeque<Frame>,
    video: VecDeque<Frame>,
    bulk: VecDeque<Frame>,
    /// Video was dropped; skip delta frames until the next keyframe.
    video_gap: bool,
    closed: bool,
}

pub struct Outbox {
    q: Mutex<Queues>,
    notify: Notify,
    space: Condvar,
}

/// Result of queueing a frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Push {
    Queued,
    /// Video was dropped; the encoder should produce a keyframe.
    NeedKeyframe,
    Closed,
}

impl Default for Outbox {
    fn default() -> Self {
        Self { q: Mutex::new(Queues::default()), notify: Notify::new(), space: Condvar::new() }
    }
}

impl Outbox {
    pub fn push(&self, frame: Frame) -> Push {
        let p = priority_of(frame.kind);
        self.push_with(frame, p)
    }

    /// Queue with an explicit priority (e.g. a control message that must stay
    /// behind file chunks already queued).
    pub fn push_with(&self, frame: Frame, priority: Priority) -> Push {
        let mut q = self.q.lock().unwrap();
        if q.closed {
            return Push::Closed;
        }
        let mut result = Push::Queued;
        match priority {
            Priority::High => {
                if q.high.len() >= HIGH_CAP {
                    q.closed = true;
                    drop(q);
                    self.notify.notify_one();
                    return Push::Closed;
                }
                q.high.push_back(frame);
            }
            Priority::Audio => {
                if q.audio.len() >= AUDIO_CAP {
                    q.audio.pop_front();
                }
                q.audio.push_back(frame);
            }
            Priority::Video => {
                let key = frame.is_keyframe();
                if key {
                    q.video_gap = false;
                    q.video.clear();
                    q.video.push_back(frame);
                } else if q.video_gap {
                    result = Push::NeedKeyframe;
                } else if q.video.len() >= VIDEO_CAP {
                    q.video.clear();
                    q.video_gap = true;
                    result = Push::NeedKeyframe;
                } else {
                    q.video.push_back(frame);
                }
            }
            Priority::Bulk => {
                // Blocking backpressure: wait for space (bounded wait).
                let deadline = std::time::Instant::now() + Duration::from_secs(30);
                while q.bulk.len() >= BULK_CAP && !q.closed {
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    if left.is_zero() {
                        return Push::Closed;
                    }
                    q = self.space.wait_timeout(q, left).unwrap().0;
                }
                if q.closed {
                    return Push::Closed;
                }
                q.bulk.push_back(frame);
            }
        }
        drop(q);
        self.notify.notify_one();
        result
    }

    /// Next frame by priority, or None once closed.
    pub async fn pop(&self) -> Option<Frame> {
        loop {
            let notified = self.notify.notified();
            {
                let mut q = self.q.lock().unwrap();
                if q.closed {
                    return None;
                }
                if let Some(f) = q.high.pop_front() {
                    return Some(f);
                }
                if let Some(f) = q.audio.pop_front() {
                    return Some(f);
                }
                if let Some(f) = q.video.pop_front() {
                    return Some(f);
                }
                if let Some(f) = q.bulk.pop_front() {
                    self.space.notify_all();
                    return Some(f);
                }
            }
            notified.await;
        }
    }

    pub fn close(&self) {
        self.q.lock().unwrap().closed = true;
        self.notify.notify_one();
        self.space.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.q.lock().unwrap().closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn priorities_and_video_drop() {
        let o = Outbox::default();
        assert_eq!(o.push(Frame::video(1, 0, true, b"k")), Push::Queued);
        for _ in 0..3 {
            assert_eq!(o.push(Frame::video(1, 0, false, b"d")), Push::Queued);
        }
        assert_eq!(o.push(Frame::video(1, 0, false, b"d")), Push::NeedKeyframe);
        assert_eq!(o.push(Frame::video(1, 0, false, b"d")), Push::NeedKeyframe);
        o.push(Frame::ctrl(&crate::proto::Ctrl::Keyframe));
        assert_eq!(o.pop().await.unwrap().kind, crate::proto::kind::CTRL);
        assert_eq!(o.push(Frame::video(1, 0, true, b"k")), Push::Queued);
        assert!(o.pop().await.unwrap().is_keyframe());
        o.close();
        assert!(o.pop().await.is_none());
    }
}
