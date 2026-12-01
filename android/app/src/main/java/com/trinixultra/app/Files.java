package com.trinixultra.app;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.List;
import java.util.Random;

/** File transfer: received files go to Downloads/Trinix Ultra; sending streams any content Uri. */
final class Files {
    static final class Transfer {
        final long id; final String peer, name; final long size; volatile long done; final boolean incoming; volatile String result; volatile boolean ok;
        Transfer(long id, String peer, String name, long size, boolean incoming) { this.id = id; this.peer = peer; this.name = name; this.size = size; this.incoming = incoming; }
    }
    private static final class In { Uri uri; OutputStream out; MessageDigest sha; long got; Transfer t; }

    static final List<Transfer> transfers = new CopyOnWriteArrayList<>();
    private static final Map<String, In> incoming = new ConcurrentHashMap<>();
    private static Context ctx;
    private static long lastNotify;

    static void init(Context c) { ctx = c; }

    private static void notifyUi(boolean force) {
        long now = System.currentTimeMillis();
        if (force || now - lastNotify > 250) { lastNotify = now; Hub.get().changed(); }
    }

    static void offer(String peer, long id, String name, long size) {
        if (!Hub.get().perms(peer).optBoolean("files", true)) { Proto.ctrl(peer, Proto.o("t", "file_cancel", "id", id, "reason", "File sharing is turned off on this tablet")); return; }
        String safe = name.replaceAll("[/\\\\\\p{Cntrl}]", "_");
        if (safe.replace(".", "").trim().isEmpty()) safe = "file";
        try {
            ContentValues v = new ContentValues();
            v.put(MediaStore.MediaColumns.DISPLAY_NAME, safe);
            v.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/Trinix Ultra");
            v.put(MediaStore.MediaColumns.IS_PENDING, 1);
            ContentResolver r = ctx.getContentResolver();
            Uri uri = r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v);
            if (uri == null) throw new IllegalStateException("Cannot create file");
            In in = new In();
            in.uri = uri; in.out = r.openOutputStream(uri); in.sha = MessageDigest.getInstance("SHA-256");
            in.t = new Transfer(id, peer, safe, size, true);
            incoming.put(peer + "|" + id, in);
            transfers.add(0, in.t);
            notifyUi(true);
        } catch (Exception e) {
            android.util.Log.w("TrinixUltra", "file offer", e);
            Proto.ctrl(peer, Proto.o("t", "file_cancel", "id", id, "reason", "Cannot save: " + e.getMessage()));
        }
    }

    static void chunk(String peer, byte[] ev, int off) {
        if (ev.length - off < 16) return;
        ByteBuffer b = ByteBuffer.wrap(ev, off, 16);
        long id = b.getLong(); long offset = b.getLong();
        In in = incoming.get(peer + "|" + id);
        if (in == null) return;
        int len = ev.length - off - 16;
        try {
            if (offset != in.got || in.got + len > in.t.size) throw new IllegalStateException("out of order");
            in.out.write(ev, off + 16, len);
            in.sha.update(ev, off + 16, len);
            in.got += len; in.t.done = in.got;
            notifyUi(false);
        } catch (Exception e) {
            android.util.Log.w("TrinixUltra", "file chunk " + offset + " got " + in.got, e);
            Proto.ctrl(peer, Proto.o("t", "file_cancel", "id", id, "reason", "Transfer error"));
            cancel(peer, id, "Transfer error");
        }
    }

    static void done(String peer, long id, String sha) {
        In in = incoming.remove(peer + "|" + id);
        if (in == null) return;
        ContentResolver r = ctx.getContentResolver();
        try { in.out.close(); } catch (Exception ignored) {}
        String got = hex(in.sha.digest());
        boolean ok = in.got == in.t.size && got.equals(sha);
        if (ok) {
            ContentValues v = new ContentValues();
            v.put(MediaStore.MediaColumns.IS_PENDING, 0);
            r.update(in.uri, v, null, null);
            in.t.ok = true; in.t.result = "Saved to Downloads/Trinix Ultra";
            Hub.get().toast("Received " + in.t.name);
        } else {
            r.delete(in.uri, null, null);
            in.t.result = "Checksum mismatch";
        }
        Proto.ctrl(peer, Proto.o("t", "file_result", "id", id, "ok", ok, "message", ok ? "" : "Checksum mismatch"));
        notifyUi(true);
    }

    static void cancel(String peer, long id, String reason) {
        In in = incoming.remove(peer + "|" + id);
        if (in != null) {
            try { in.out.close(); } catch (Exception ignored) {}
            try { ctx.getContentResolver().delete(in.uri, null, null); } catch (Exception ignored) {}
            in.t.result = reason;
        }
        for (Transfer t : transfers) if (t.id == id && t.peer.equals(peer) && t.result == null) t.result = reason.isEmpty() ? "Cancelled" : reason;
        notifyUi(true);
    }

    static void result(String peer, long id, boolean ok, String message) {
        for (Transfer t : transfers) if (t.id == id && t.peer.equals(peer) && !t.incoming) { t.ok = ok; t.result = ok ? "Delivered" : message; }
        notifyUi(true);
    }

    static void peerGone(String peer) {
        for (String k : incoming.keySet()) if (k.startsWith(peer + "|")) cancel(peer, Long.parseLong(k.substring(peer.length() + 1)), "Connection lost");
    }

    /** Send content Uris to a peer on a background thread. */
    static void send(String peer, List<Uri> uris) {
        new Thread(() -> { for (Uri u : uris) sendOne(peer, u); }, "txu-send").start();
    }

    private static void sendOne(String peer, Uri uri) {
        ContentResolver r = ctx.getContentResolver();
        String name = "file"; long size = -1;
        try (Cursor c = r.query(uri, new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE}, null, null, null)) {
            if (c != null && c.moveToFirst()) { name = c.getString(0); if (!c.isNull(1)) size = c.getLong(1); }
        } catch (Exception ignored) {}
        long id = new Random().nextLong() >>> 1;
        Transfer t = new Transfer(id, peer, name, Math.max(size, 0), false);
        transfers.add(0, t);
        notifyUi(true);
        try (InputStream in = r.openInputStream(uri)) {
            if (in == null) throw new IllegalStateException("Cannot read file");
            if (size < 0) { // unknown size: buffer to count (small files only)
                java.io.ByteArrayOutputStream bo = new java.io.ByteArrayOutputStream(); byte[] tmp = new byte[65536]; int k;
                while ((k = in.read(tmp)) > 0) bo.write(tmp, 0, k);
                byte[] all = bo.toByteArray(); size = all.length;
                sendBytes(peer, id, name, new java.io.ByteArrayInputStream(all), size, t);
            } else sendBytes(peer, id, name, in, size, t);
        } catch (Exception e) {
            t.result = "Failed: " + e.getMessage();
            Proto.ctrl(peer, Proto.o("t", "file_cancel", "id", id, "reason", "Sender error"));
            notifyUi(true);
        }
    }

    private static void sendBytes(String peer, long id, String name, InputStream in, long size, Transfer t) throws Exception {
        if (!Proto.ctrl(peer, Proto.o("t", "file_offer", "id", id, "name", name, "size", size))) { t.result = "Device is offline"; notifyUi(true); return; }
        MessageDigest sha = MessageDigest.getInstance("SHA-256");
        byte[] buf = new byte[256 * 1024];
        long off = 0; int n;
        while ((n = in.read(buf)) > 0) {
            if (t.result != null) return;
            sha.update(buf, 0, n);
            if (!Core.send(peer, Core.FILE, Proto.file(id, off, buf, n))) { t.result = "Connection lost"; notifyUi(true); return; }
            off += n; t.done = off;
            notifyUi(false);
        }
        Core.nativeSendOrdered(peer, Core.CTRL, Proto.json(Proto.o("t", "file_done", "id", id, "sha256", hex(sha.digest()))));
    }

    static String hex(byte[] b) { StringBuilder s = new StringBuilder(); for (byte x : b) s.append(String.format("%02x", x & 255)); return s.toString(); }
}
