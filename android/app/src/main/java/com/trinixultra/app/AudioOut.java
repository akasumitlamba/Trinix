package com.trinixultra.app;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import java.nio.ByteBuffer;
import java.util.Iterator;
import java.util.Map;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.ConcurrentHashMap;

/** Plays PCM received from peers (their system sound or microphone). */
final class AudioOut {
    private static final class Player {
        final AudioTrack track; final ArrayBlockingQueue<byte[]> q = new ArrayBlockingQueue<>(25); final int rate, ch; volatile boolean run = true;
        Player(int rate, int ch) {
            this.rate = rate; this.ch = ch;
            int mask = ch == 1 ? AudioFormat.CHANNEL_OUT_MONO : AudioFormat.CHANNEL_OUT_STEREO;
            int min = AudioTrack.getMinBufferSize(rate, mask, AudioFormat.ENCODING_PCM_16BIT);
            track = new AudioTrack.Builder()
                    .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                    .setAudioFormat(new AudioFormat.Builder().setSampleRate(rate).setChannelMask(mask).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                    .setBufferSizeInBytes(Math.max(min * 2, rate * ch * 2 / 10)).setTransferMode(AudioTrack.MODE_STREAM)
                    .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY).build();
            track.play();
            Thread t = new Thread(() -> {
                while (run) {
                    try { byte[] b = q.take(); if (b.length == 0) break; track.write(b, 0, b.length); } catch (InterruptedException e) { break; }
                }
                try { track.stop(); } catch (Exception ignored) {}
                track.release();
            }, "txu-audio-out");
            t.start();
        }
        void close() { run = false; q.clear(); q.offer(new byte[0]); }
    }

    private static final Map<String, Player> players = new ConcurrentHashMap<>();
    private static long lastLog;

    static void play(String peer, byte[] ev, int off) {
        if (ev.length - off < 6) return;
        ByteBuffer b = ByteBuffer.wrap(ev, off, ev.length - off);
        int source = b.get() & 255; int rate = b.getInt(); int ch = b.get() & 255;
        if (rate < 8000 || rate > 96000 || ch < 1 || ch > 2) return;
        String key = peer + "|" + source;
        Player p = players.get(key);
        if (p == null || p.rate != rate || p.ch != ch) {
            if (p != null) p.close();
            try { p = new Player(rate, ch); } catch (Exception e) { return; }
            players.put(key, p);
            android.util.Log.i("TrinixUltra", "audio: playing " + (source == 1 ? "microphone" : "sound") + " from " + peer.substring(0, 8) + " " + rate + "Hz x" + ch);
            Hub.get().changed();
        }
        byte[] pcm = new byte[ev.length - off - 6];
        System.arraycopy(ev, off + 6, pcm, 0, pcm.length);
        long now = System.currentTimeMillis();
        if (now - lastLog > 3000) {
            lastLog = now;
            int peak = 0;
            for (int i = 0; i + 1 < pcm.length; i += 2) peak = Math.max(peak, Math.abs((short) ((pcm[i] & 255) | (pcm[i + 1] << 8))));
            android.util.Log.i("TrinixUltra", "audio: level " + peak + " queue " + p.q.size() + " state " + p.track.getPlayState());
        }
        if (!p.q.offer(pcm)) { p.q.poll(); p.q.offer(pcm); }
    }

    static boolean playing(String peer, int source) { return players.containsKey(peer + "|" + source); }

    static void stop(String peer, int source) { Player p = players.remove(peer + "|" + source); if (p != null) p.close(); Hub.get().changed(); }

    static void stopPeer(String peer) {
        for (Iterator<Map.Entry<String, Player>> it = players.entrySet().iterator(); it.hasNext(); ) {
            Map.Entry<String, Player> e = it.next();
            if (e.getKey().startsWith(peer + "|")) { e.getValue().close(); it.remove(); }
        }
    }
}
