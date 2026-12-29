# Wire protocol (v1)

Defined in `crates/core/src/proto.rs`; the Android app reads the same payloads (`Proto.java`).

## Transport
- TCP 38400, TLS 1.3 (rustls). Both sides present a self-signed ECDSA P-256 certificate; the **device ID is the SHA-256 of the certificate**.
- Framing: `u32 length (BE, counts kind + payload) | u8 kind | payload`, max 16 MiB.
- One connection per device pair (if both dial, the connection dialed by the smaller ID wins). Keepalive every 2 s (kind 0), 10 s timeout.

## Handshake (JSON, kind 1)
1. Client → `hello {v, id, name, kind, mode: "pair"|"resume"}`; `id` must equal its certificate fingerprint.
2. **pair:** SPAKE2 (Ed25519 group) on the 6-digit code: `spake {msg}` both ways, then key confirmation `confirm {mac}` = HMAC-SHA256(K, "trinix-ultra-pair-v1|client|<client id>|<server id>") and the server's `…|server|…`. This binds the code to both certificates (no MITM). Pairing windows last 3 minutes, 5 attempts.
3. **resume:** server checks the client ID is trusted; client checks the server certificate matches the expected ID.
4. Server → `welcome {id, name, kind}` or `reject {reason}`.

## Frame kinds
| kind | payload |
|---|---|
| 1 CTRL | JSON `Ctrl` (`"t"` tag) |
| 2 INPUT | JSON `InputEvent` (`"e"` tag); coordinates normalized 0..1; keys are Linux evdev codes |
| 3 VIDEO | `u32 stream | u64 pts_us | u8 flags(bit0 key) | H.264 Annex-B access unit` (keyframes carry SPS/PPS) |
| 4 AUDIO | `u8 source (0 system, 1 mic) | u32 rate | u8 channels | s16le PCM` (20 ms chunks) |
| 5 FILE | `u64 id | u64 offset | bytes` (256 KiB chunks) |
| 6 CLIP_IMAGE | PNG |

Send priorities: control/input first, then audio (oldest dropped), video (dropped until next keyframe), file chunks (sender waits). `file_done` is queued behind the file's chunks.

## Control messages
`info`, `desk` (newest `rev, author` wins; flooded to all peers), `view_request {control, extend}`, `view_started {stream,w,h,control}`, `view_denied`, `view_stop`, `keyframe`, `stats`, `kvm_enter {x,y,edge}`, `kvm_leave`, `clip_text`, `file_offer/file_done/file_result/file_cancel`, `audio_request {source,on}`, `audio_state {source,on,error}`, `display_set {mode}`, `display_state {mode, confirm_secs}`, `display_keep {keep}` (mode: `extend`, `duplicate`, `only`), `notice`.

## Discovery
UDP 38401 broadcast JSON `{"p":"txu","v":1,"op":"announce"|"probe","id","name","kind","port"}` every 3 s; a probe makes everyone answer at once.

## Desk
`Desk {rev, author, cards:[{id,x,y,w,h,role: own|second_screen|mirror, host}]}`. Edge crossing uses touching card edges (±24 units) of devices in the `own` role. A card in `second_screen`/`mirror` role makes that device request the stream from `host`.
