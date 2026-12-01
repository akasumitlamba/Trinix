package com.trinixultra.app;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;

/** Builders/parsers for the wire protocol payloads (mirror of crates/core/src/proto.rs). */
final class Proto {
    private Proto() {}

    static byte[] json(JSONObject o) { return o.toString().getBytes(StandardCharsets.UTF_8); }

    static JSONObject obj(String t) {
        try { return new JSONObject().put("t", t); } catch (Exception e) { throw new IllegalStateException(e); }
    }

    static JSONObject o(Object... kv) {
        JSONObject j = new JSONObject();
        try { for (int i = 0; i + 1 < kv.length; i += 2) j.put((String) kv[i], kv[i + 1]); } catch (Exception e) { throw new IllegalStateException(e); }
        return j;
    }

    static boolean ctrl(String peer, JSONObject msg) { return Core.send(peer, Core.CTRL, json(msg)); }

    static boolean input(String peer, JSONObject ev) { return Core.send(peer, Core.INPUT, json(ev)); }

    static byte[] video(int stream, long ptsUs, boolean key, byte[] au, int off, int len) {
        ByteBuffer b = ByteBuffer.allocate(13 + len);
        b.putInt(stream).putLong(ptsUs).put((byte) (key ? 1 : 0)).put(au, off, len);
        return b.array();
    }

    static byte[] audio(int source, int rate, int channels, byte[] pcm, int len) {
        ByteBuffer b = ByteBuffer.allocate(6 + len);
        b.put((byte) source).putInt(rate).put((byte) channels).put(pcm, 0, len);
        return b.array();
    }

    static byte[] file(long id, long offset, byte[] data, int len) {
        ByteBuffer b = ByteBuffer.allocate(16 + len);
        b.putLong(id).putLong(offset).put(data, 0, len);
        return b.array();
    }

    static String audioSource(int code) { return code == 1 ? "mic" : "system"; }
    static int audioCode(String s) { return "mic".equals(s) ? 1 : 0; }
}
