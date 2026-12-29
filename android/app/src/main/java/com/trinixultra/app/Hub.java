package com.trinixultra.app;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.widget.Toast;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.CopyOnWriteArraySet;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * The Android engine: routes protocol messages to the platform pieces
 * (viewer, screen share, accessibility input, audio, files, clipboard) and
 * keeps the state the UI shows. Mirrors crates/desktop/src/engine.rs.
 */
public final class Hub {
    private static final Hub INSTANCE = new Hub();
    public static Hub get() { return INSTANCE; }

    Context app;
    final Handler main = new Handler(Looper.getMainLooper());
    Handler worker;
    final Set<Runnable> listeners = new CopyOnWriteArraySet<>();

    volatile JSONArray peers = new JSONArray();
    volatile JSONArray nearby = new JSONArray();
    volatile JSONObject desk = new JSONObject();
    volatile JSONObject pairResult;
    /** Peer whose keyboard/mouse currently drives this device. */
    volatile String inputOwner;
    /** Receive routes the user asked for: peer|source. */
    final Set<String> wanted = new CopyOnWriteArraySet<>();
    /** Viewer opened because of the desk role. */
    volatile String roleViewer;
    private volatile boolean roleExtend;
    /** How each PC shows its screen here, as it reported it: extend, duplicate or only. */
    final java.util.Map<String, String> hostDisplay = new java.util.concurrent.ConcurrentHashMap<>();

    void attach(Context c) {
        if (app != null) return;
        app = c;
        HandlerThread t = new HandlerThread("txu-hub");
        t.start();
        worker = new Handler(t.getLooper());
        try { peers = new JSONArray(Core.nativePeers()); desk = new JSONObject(Core.nativeDesk()); } catch (Exception ignored) {}
        Files.init(c);
    }

    void changed() { for (Runnable r : listeners) main.post(r); main.post(CoreService::refresh); }

    void toast(String s) { main.post(() -> Toast.makeText(app, s, Toast.LENGTH_LONG).show()); }

    // ------------------------------------------------------------ state helpers

    JSONObject peer(String id) {
        JSONArray p = peers;
        for (int i = 0; i < p.length(); i++) { JSONObject o = p.optJSONObject(i); if (o != null && id.equals(o.optString("id"))) return o; }
        return null;
    }

    String name(String id) { JSONObject p = peer(id); return p == null ? id.substring(0, Math.min(8, id.length())) : p.optString("name"); }

    boolean online(String id) { JSONObject p = peer(id); return p != null && p.optBoolean("online"); }

    JSONObject perms(String id) {
        JSONObject p = peer(id);
        JSONObject perms = p == null ? null : p.optJSONObject("perms");
        return perms == null ? Proto.o("control", "always", "view", "always", "clipboard", true, "files", true, "audio", true) : perms;
    }

    JSONObject card(String id) {
        JSONArray cards = desk.optJSONArray("cards");
        if (cards == null) return null;
        for (int i = 0; i < cards.length(); i++) { JSONObject c = cards.optJSONObject(i); if (c != null && id.equals(c.optString("id"))) return c; }
        return null;
    }

    JSONObject caps(String id) {
        JSONObject p = peer(id);
        JSONObject info = p == null ? null : p.optJSONObject("info");
        JSONObject caps = info == null ? null : info.optJSONObject("caps");
        return caps == null ? new JSONObject() : caps;
    }

    // ------------------------------------------------------------ events (txu-events thread)

    void onEvent(byte[] ev) {
        int type = ev[0];
        try {
            switch (type) {
                case 1: peers = new JSONArray(str(ev, 1)); worker.post(this::applyRole); changed(); break;
                case 2: nearby = new JSONArray(str(ev, 1)); changed(); break;
                case 3: { String id = str(ev, 1); worker.post(() -> restoreRoutes(id)); changed(); break; }
                case 4: { String id = str(ev, 1); worker.post(() -> peerGone(id)); changed(); break; }
                case 5: onFrame(ev); break;
                case 6: desk = new JSONObject(str(ev, 1)); worker.post(this::applyRole); changed(); break;
                case 7: pairResult = new JSONObject(str(ev, 1)); if (pairResult.optBoolean("ok")) toast("Paired"); changed(); break;
                case 8: ShareService.keyframe(); break;
            }
        } catch (Exception e) {
            android.util.Log.w("TrinixUltra", "event", e);
        }
    }

    static String str(byte[] b, int off) { return new String(b, off, b.length - off, StandardCharsets.UTF_8); }

    private void onFrame(byte[] ev) {
        int idLen = ev[1] & 255;
        String peer = new String(ev, 2, idLen, StandardCharsets.US_ASCII);
        int kind = ev[2 + idLen];
        int off = 3 + idLen;
        switch (kind) {
            case Core.VIDEO: ViewerActivity.feed(peer, ev, off); break;
            case Core.AUDIO: if (perms(peer).optBoolean("audio", true)) AudioOut.play(peer, ev, off); break;
            // Files and input stay ordered with control messages (offer before chunks, enter before moves).
            case Core.FILE: worker.post(() -> Files.chunk(peer, ev, off)); break;
            case Core.INPUT: {
                String json = new String(ev, off, ev.length - off, StandardCharsets.UTF_8);
                worker.post(() -> onInput(peer, json));
                break;
            }
            case Core.CTRL: {
                String json = new String(ev, off, ev.length - off, StandardCharsets.UTF_8);
                worker.post(() -> { try { onCtrl(peer, new JSONObject(json)); } catch (Exception e) { android.util.Log.w("TrinixUltra", "ctrl", e); } });
                break;
            }
            default: break;
        }
    }

    private void onInput(String peer, String json) {
        try {
            JSONObject e = new JSONObject(json);
            boolean viewer = ShareService.controlAllowed(peer);
            if (viewer || peer.equals(inputOwner)) InputService.inject(e, viewer);
        } catch (Exception ignored) {}
    }

    private void onCtrl(String peer, JSONObject m) {
        String t = m.optString("t");
        android.util.Log.i("TrinixUltra", "ctrl " + t + " from " + peer.substring(0, 8));
        switch (t) {
            case "view_request": {
                String view = perms(peer).optString("view", "ask");
                if ("never".equals(view)) { Proto.ctrl(peer, Proto.o("t", "view_denied", "reason", "Screen viewing is turned off on this device")); break; }
                boolean control = m.optBoolean("control") && !"never".equals(perms(peer).optString("control"));
                ShareService.requestViewer(app, peer, control);
                break;
            }
            case "view_started": ViewerActivity.started(peer, m.optInt("w"), m.optInt("h"), m.optBoolean("control")); break;
            case "view_denied": ViewerActivity.status(peer, "Not shared: " + m.optString("reason")); toast(name(peer) + ": " + m.optString("reason")); break;
            case "view_stop":
                if (ShareService.isViewer(peer)) ShareService.removeViewer(peer);
                else ViewerActivity.status(peer, "Sharing stopped");
                break;
            case "keyframe": ShareService.keyframe(); break;
            case "kvm_enter": {
                if ("never".equals(perms(peer).optString("control"))) { Proto.ctrl(peer, Proto.o("t", "notice", "text", "Control is turned off on this tablet")); break; }
                String prev = inputOwner;
                if (prev != null && !prev.equals(peer)) Proto.ctrl(prev, Proto.o("t", "notice", "text", name(peer) + " took control"));
                inputOwner = peer;
                if (!InputService.enter((float) m.optDouble("x", .5), (float) m.optDouble("y", .5)))
                    Proto.ctrl(peer, Proto.o("t", "notice", "text", "Turn on \"Trinix Ultra control\" in the tablet's Accessibility settings"));
                break;
            }
            case "kvm_leave":
                clipTarget = peer;
                if (peer.equals(inputOwner)) { inputOwner = null; InputService.leave(); }
                else pushClipboard(peer);
                break;
            case "clip_text": if (perms(peer).optBoolean("clipboard", true)) setClipboard(m.optString("text")); break;
            case "file_offer": Files.offer(peer, m.optLong("id"), m.optString("name"), m.optLong("size")); break;
            case "file_done": Files.done(peer, m.optLong("id"), m.optString("sha256")); break;
            case "file_cancel": Files.cancel(peer, m.optLong("id"), m.optString("reason")); break;
            case "file_result": Files.result(peer, m.optLong("id"), m.optBoolean("ok"), m.optString("message")); break;
            case "audio_request": {
                String src = m.optString("source");
                boolean on = m.optBoolean("on");
                if (on && !perms(peer).optBoolean("audio", true)) { Proto.ctrl(peer, Proto.o("t", "audio_state", "source", src, "on", false, "error", "Audio sharing is turned off on this tablet")); break; }
                if ("mic".equals(src)) { if (on) MicService.addPeer(app, peer); else MicService.removePeer(peer); }
                else { if (on) ShareService.requestAudio(app, peer); else ShareService.removeAudio(peer); }
                changed();
                break;
            }
            case "audio_state":
                if (!m.optBoolean("on")) {
                    AudioOut.stop(peer, Proto.audioCode(m.optString("source")));
                    wanted.remove(peer + "|" + m.optString("source"));
                    if (!m.optString("error").isEmpty()) toast(name(peer) + ": " + m.optString("error"));
                    changed();
                }
                break;
            case "display_state":
                hostDisplay.put(peer, m.optString("mode"));
                ViewerActivity.confirmDisplay(peer, m.optInt("confirm_secs"));
                changed();
                break;
            case "notice": toast(name(peer) + ": " + m.optString("text")); break;
            default: break;
        }
    }

    private void peerGone(String peer) {
        if (peer.equals(inputOwner)) { inputOwner = null; InputService.leave(); }
        ShareService.removeViewer(peer);
        ShareService.removeAudio(peer);
        MicService.removePeer(peer);
        AudioOut.stopPeer(peer);
        ViewerActivity.status(peer, "Disconnected · waiting to reconnect");
        Files.peerGone(peer);
    }

    // ------------------------------------------------------------ desk roles

    /** Our card's role decides what this tablet shows: its own screen, a second screen, or a mirror. */
    void applyRole() {
        JSONObject me = card(Core.id);
        String role = me == null ? "own" : me.optString("role", "own");
        String host = me == null ? "" : me.optString("host", "");
        boolean wantView = !"own".equals(role) && !host.isEmpty() && online(host) && perms(host).optBoolean("project", true);
        String current = roleViewer;
        if (current != null && (!wantView || !current.equals(host))) {
            roleViewer = null;
            ViewerActivity.close(current);
        }
        boolean extend = "second_screen".equals(role);
        // The same PC may also switch between Extend and Duplicate.
        if (wantView && (!host.equals(roleViewer) || extend != roleExtend)) {
            roleViewer = host;
            roleExtend = extend;
            main.post(() -> {
                Intent i = new Intent(app, ViewerActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        .putExtra("peer", host).putExtra("extend", extend).putExtra("byRole", true);
                try { app.startActivity(i); } catch (Exception e) { toast("Open Trinix Ultra to show " + name(host) + "'s screen"); }
            });
        }
    }

    void setRole(String id, String role, String host) { Core.nativeSetRole(id, role, host); }

    // ------------------------------------------------------------ clipboard (follows focus)

    private String lastClip;
    volatile String clipTarget;

    /** Called on the main thread by InputService just before the keyboard is handed back. */
    void pushClipboardNow(Context c) {
        String peer = clipTarget;
        if (peer != null) pushClipboard(peer);
    }

    void setClipboard(String text) {
        lastClip = text;
        main.post(() -> {
            try {
                ClipboardManager cm = (ClipboardManager) app.getSystemService(Context.CLIPBOARD_SERVICE);
                cm.setPrimaryClip(ClipData.newPlainText("Trinix Ultra", text));
            } catch (Exception ignored) {}
        });
    }

    /** Hand our clipboard to the device focus moved to (when Android lets us read it). */
    void pushClipboard(String peer) {
        if (!perms(peer).optBoolean("clipboard", true) || !caps(peer).optBoolean("clipboard")) return;
        main.post(() -> {
            String text = TrinixKeyboard.readClipboard(app);
            if (text == null) {
                try {
                    ClipboardManager cm = (ClipboardManager) app.getSystemService(Context.CLIPBOARD_SERVICE);
                    ClipData c = cm.getPrimaryClip();
                    if (c != null && c.getItemCount() > 0) { CharSequence s = c.getItemAt(0).coerceToText(app); text = s == null ? null : s.toString(); }
                } catch (Exception ignored) {}
            }
            if (text != null && !text.isEmpty() && !text.equals(lastClip) && text.length() < 4_000_000) {
                lastClip = text;
                final String t = text;
                worker.post(() -> Proto.ctrl(peer, Proto.o("t", "clip_text", "text", t)));
            }
        });
    }

    // ------------------------------------------------------------ audio routes (receiver side)

    /** Remember the tablet's own switches per device (restored when it reconnects). */
    void rememberRoute(String peer, String route, boolean on) {
        java.util.Set<String> set = new java.util.HashSet<>(app.getSharedPreferences("txu", 0).getStringSet("routes", new java.util.HashSet<>()));
        if (on) set.add(peer + "|" + route); else set.remove(peer + "|" + route);
        app.getSharedPreferences("txu", 0).edit().putStringSet("routes", set).apply();
    }

    void restoreRoutes(String peer) {
        for (String r : app.getSharedPreferences("txu", 0).getStringSet("routes", new java.util.HashSet<>())) {
            if (!r.startsWith(peer + "|")) continue;
            String route = r.substring(peer.length() + 1);
            if (route.equals("mic")) MicService.addPeer(app, peer);
            else if (route.equals("speaker")) requestAudio(peer, "system", true);
            else if (route.equals("sound")) ShareService.requestAudio(app, peer);
        }
    }

    void requestAudio(String peer, String source, boolean on) {
        if (on) wanted.add(peer + "|" + source); else { wanted.remove(peer + "|" + source); AudioOut.stop(peer, Proto.audioCode(source)); }
        worker.post(() -> Proto.ctrl(peer, Proto.o("t", "audio_request", "source", source, "on", on)));
        changed();
    }

    static Set<String> set(String... s) { return new HashSet<>(Arrays.asList(s)); }
}
