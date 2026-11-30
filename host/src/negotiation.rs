//! Optional viewer limits carried in the existing Hello capabilities.
use std::collections::VecDeque;
use trinix_core::{Frame, Message, Transport, TransportError};

/// Keep bounded per-session limits so Resume keeps the negotiated canvas.
#[derive(Default)]
pub struct VideoLimits(VecDeque<(u64, u32)>);
impl VideoLimits {
    /// Unknown capabilities leave desktop viewers at their original resolution.
    pub fn requested(&self, frame: &Frame) -> Option<u32> {
        match Message::from_frame_parts(frame.kind, &frame.payload).ok()? {
            Message::Hello { capabilities, .. } => capabilities
                .iter()
                .any(|value| value == "h264-max-edge=1280")
                .then_some(1280),
            Message::Resume { session_id, .. } => self
                .0
                .iter()
                .find(|(id, _)| *id == session_id)
                .map(|(_, edge)| *edge),
            _ => None,
        }
    }
    /// Limits are advisory metadata, never viewing authorization.
    pub fn remember(&mut self, id: u64, edge: Option<u32>) {
        if let Some(edge) = edge {
            self.0.retain(|(old, _)| *old != id);
            if self.0.len() >= 64 {
                self.0.pop_front();
            }
            self.0.push_back((id, edge));
        }
    }
}
/// Replay the inspected first frame to the unchanged session authorization flow.
pub struct PrefetchedTransport {
    /// Already received Hello/Resume.
    pub first: Option<Frame>,
    /// Authenticated underlying transport.
    pub inner: Box<dyn Transport>,
}
#[async_trait::async_trait]
impl Transport for PrefetchedTransport {
    async fn send(&mut self, kind: u8, payload: &[u8]) -> Result<(), TransportError> {
        self.inner.send(kind, payload).await
    }
    async fn recv(&mut self) -> Result<Frame, TransportError> {
        match self.first.take() {
            Some(first) => Ok(first),
            None => self.inner.recv().await,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(message: Message) -> Frame {
        let (kind, payload) = message.to_frame_parts().unwrap();
        Frame { kind, payload }
    }
    #[test]
    fn mobile_limit_survives_resume_without_limiting_desktop_hello() {
        let mut limits = VideoLimits::default();
        let mobile = frame(Message::Hello {
            proto_version: trinix_core::PROTOCOL_VERSION,
            device_name: "Tablet".into(),
            role: trinix_core::Role::Viewer,
            capabilities: vec!["h264-max-edge=1280".into()],
        });
        let edge = limits.requested(&mobile);
        assert_eq!(edge, Some(1280));
        limits.remember(42, edge);
        assert_eq!(
            limits.requested(&frame(Message::Resume {
                session_id: 42,
                last_seq: 1
            })),
            Some(1280)
        );
        assert_eq!(
            limits.requested(&frame(Message::Resume {
                session_id: 43,
                last_seq: 1
            })),
            None
        );
        let desktop = frame(Message::Hello {
            proto_version: trinix_core::PROTOCOL_VERSION,
            device_name: "PC".into(),
            role: trinix_core::Role::Viewer,
            capabilities: vec!["h264".into()],
        });
        assert_eq!(limits.requested(&desktop), None);
        for id in 0..100 {
            limits.remember(id, Some(1280));
        }
        assert_eq!(limits.0.len(), 64);
    }
}
