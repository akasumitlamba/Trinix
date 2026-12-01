package com.trinixultra.app;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaRecorder;
import android.os.IBinder;
import java.util.Set;
import java.util.concurrent.CopyOnWriteArraySet;

/** Streams this tablet's microphone to peers that asked for it ("Wireless mic"). */
public final class MicService extends Service {
    static final Set<String> peers = new CopyOnWriteArraySet<>();
    private static volatile MicService instance;
    private volatile boolean run;

    static void addPeer(Context c, String peer) {
        if (c.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false, "error", "Allow microphone access in Trinix Ultra on the tablet first"));
            Hub.get().toast("Allow microphone access so " + Hub.get().name(peer) + " can use this mic");
            return;
        }
        peers.add(peer);
        try { c.startForegroundService(new Intent(c, MicService.class)); } catch (Exception e) {
            peers.remove(peer);
            Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false, "error", "Open Trinix Ultra on the tablet to start the microphone"));
            return;
        }
        Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", true));
    }

    static void removePeer(String peer) {
        if (peers.remove(peer) && peers.isEmpty() && instance != null) instance.stopSelf();
    }

    static boolean sendingTo(String peer) { return peers.contains(peer); }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && "stop".equals(intent.getAction())) {
            for (String p : peers) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "mic", "on", false));
            peers.clear(); stopSelf(); return START_NOT_STICKY;
        }
        instance = this;
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("mic", "Wireless microphone", NotificationManager.IMPORTANCE_LOW));
        PendingIntent stop = PendingIntent.getService(this, 2, new Intent(this, MicService.class).setAction("stop"), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, "mic").setSmallIcon(android.R.drawable.ic_btn_speak_now)
                .setContentTitle("Microphone shared").setContentText("A paired PC is using this microphone").setOngoing(true)
                .addAction(new Notification.Action.Builder(null, "Stop", stop).build()).build();
        startForeground(3, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE);
        if (!run) { run = true; new Thread(this::loop, "txu-mic").start(); }
        Hub.get().changed();
        return START_NOT_STICKY;
    }

    private void loop() {
        int rate = 48000;
        int min = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
        AudioRecord rec;
        try {
            rec = new AudioRecord(MediaRecorder.AudioSource.VOICE_COMMUNICATION, rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, Math.max(min, 9600));
            rec.startRecording();
        } catch (Exception e) {
            for (String p : peers) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "mic", "on", false, "error", "Microphone unavailable"));
            peers.clear(); stopSelf(); return;
        }
        android.util.Log.i("TrinixUltra", "mic: streaming to " + peers.size() + " device(s)");
        byte[] buf = new byte[1920]; // 20 ms
        while (run && !peers.isEmpty()) {
            int n = rec.read(buf, 0, buf.length);
            if (n <= 0) continue;
            byte[] frame = Proto.audio(1, rate, 1, buf, n);
            for (String p : peers) Core.send(p, Core.AUDIO, frame);
        }
        rec.stop(); rec.release();
        run = false;
    }

    @Override public void onDestroy() { stopForeground(STOP_FOREGROUND_REMOVE); run = false; instance = null; Hub.get().changed(); super.onDestroy(); }
    @Override public IBinder onBind(Intent i) { return null; }
}
