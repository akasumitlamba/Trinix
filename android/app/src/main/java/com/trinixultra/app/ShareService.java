package com.trinixultra.app;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioPlaybackCaptureConfiguration;
import android.media.AudioRecord;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaFormat;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.view.Surface;
import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArraySet;

/**
 * Shares this tablet's screen (and optionally its sound) with paired devices.
 * Android's own capture prompt is the consent; one prompt serves every viewer
 * until sharing stops. Video: MediaProjection → MediaCodec H.264 (baseline).
 */
public final class ShareService extends Service {
    static final Map<String, Boolean> viewers = new ConcurrentHashMap<>();
    static final Map<String, Boolean> pendingViewers = new ConcurrentHashMap<>();
    static final Set<String> audioPeers = new CopyOnWriteArraySet<>();
    static final Set<String> pendingAudio = new CopyOnWriteArraySet<>();
    private static volatile ShareService instance;
    private static volatile boolean consentShowing;

    private HandlerThread thread;
    private Handler worker;
    private MediaProjection projection;
    private MediaCodec encoder;
    private VirtualDisplay display;
    private Surface surface;
    private byte[] headers = new byte[0];
    private final int stream = new Random().nextInt(Integer.MAX_VALUE);
    private int width, height;
    private volatile boolean audioRunning;
    private long started;
    private volatile boolean encoderFailed;
    private MediaFormat lastFormat;

    // ------------------------------------------------------------ requests (from Hub)

    static void requestViewer(Context c, String peer, boolean control) {
        ShareService s = instance;
        if (s != null && s.projection != null) { s.worker.post(() -> s.addViewer(peer, control)); return; }
        pendingViewers.put(peer, control);
        askConsent(c);
    }

    static void requestAudio(Context c, String peer) {
        ShareService s = instance;
        if (s != null && s.projection != null) { s.worker.post(() -> s.addAudio(peer)); return; }
        pendingAudio.add(peer);
        askConsent(c);
    }

    private static void askConsent(Context c) {
        if (consentShowing) return;
        consentShowing = true;
        try {
            c.startActivity(new Intent(c, ShareActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Exception e) {
            consentShowing = false;
            denyPending("Open Trinix Ultra on the tablet to allow screen sharing");
        }
    }

    static void consentResult(Context c, int code, Intent data) {
        consentShowing = false;
        if (code != Activity.RESULT_OK || data == null) { denyPending("Declined on the tablet"); return; }
        c.startForegroundService(new Intent(c, ShareService.class).putExtra("code", code).putExtra("data", data));
    }

    static void denyPending(String reason) {
        for (String p : pendingViewers.keySet()) Proto.ctrl(p, Proto.o("t", "view_denied", "reason", reason));
        for (String p : pendingAudio) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "system", "on", false, "error", reason));
        pendingViewers.clear(); pendingAudio.clear();
    }

    static boolean isViewer(String peer) { return viewers.containsKey(peer); }
    static boolean controlAllowed(String peer) { Boolean c = viewers.get(peer); return c != null && c; }
    static boolean sharing() { return instance != null && instance.projection != null; }

    static void removeViewer(String peer) {
        ShareService s = instance;
        if (viewers.remove(peer) != null && s != null) s.worker.post(s::maybeStop);
        Hub.get().changed();
    }

    static void removeAudio(String peer) {
        ShareService s = instance;
        if (audioPeers.remove(peer) && s != null) s.worker.post(s::maybeStop);
        Hub.get().changed();
    }

    static void keyframe() {
        ShareService s = instance;
        if (s != null && s.encoder != null) s.worker.post(() -> {
            try { Bundle b = new Bundle(); b.putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0); s.encoder.setParameters(b); } catch (Exception ignored) {}
        });
    }

    static void stopAll() {
        ShareService s = instance;
        if (s != null) s.stopSelf();
    }

    // ------------------------------------------------------------ service

    @Override public void onCreate() {
        super.onCreate();
        instance = this;
        thread = new HandlerThread("txu-share");
        thread.start();
        worker = new Handler(thread.getLooper());
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && "stop".equals(intent.getAction())) { stopSelf(); return START_NOT_STICKY; }
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("share", "Screen sharing", NotificationManager.IMPORTANCE_LOW));
        PendingIntent stop = PendingIntent.getService(this, 1, new Intent(this, ShareService.class).setAction("stop"), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, "share").setSmallIcon(android.R.drawable.presence_video_online)
                .setContentTitle("Sharing this screen").setContentText("Tap Stop to end sharing with every device").setOngoing(true)
                .addAction(new Notification.Action.Builder(null, "Stop sharing", stop).build()).build();
        startForeground(2, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        if (intent == null) { stopSelf(); return START_NOT_STICKY; }
        int code = intent.getIntExtra("code", 0);
        Intent data = intent.getParcelableExtra("data");
        worker.post(() -> {
            try {
                projection = getSystemService(MediaProjectionManager.class).getMediaProjection(code, data);
                projection.registerCallback(new MediaProjection.Callback() { @Override public void onStop() { stopSelf(); } }, worker);
                for (Map.Entry<String, Boolean> e : pendingViewers.entrySet()) addViewer(e.getKey(), e.getValue());
                pendingViewers.clear();
                for (String p : pendingAudio) addAudio(p);
                pendingAudio.clear();
            } catch (Exception e) {
                android.util.Log.w("TrinixUltra", "share", e);
                denyPending("Could not start sharing: " + e.getMessage());
                stopSelf();
            }
        });
        return START_NOT_STICKY;
    }

    private void addViewer(String peer, boolean control) {
        viewers.put(peer, control);
        try {
            if (encoder == null) startVideo();
            Proto.ctrl(peer, Proto.o("t", "view_started", "stream", stream, "w", width, "h", height, "control", control && InputService.enabled()));
            keyframe();
            if (control && !InputService.enabled()) Proto.ctrl(peer, Proto.o("t", "notice", "text", "Turn on \"Trinix Ultra control\" in the tablet's Accessibility settings to control it"));
            Hub.get().toast(Hub.get().name(peer) + " is viewing this screen");
        } catch (Exception e) {
            android.util.Log.w("TrinixUltra", "video", e);
            viewers.remove(peer);
            Proto.ctrl(peer, Proto.o("t", "view_denied", "reason", "Encoder error: " + e.getMessage()));
        }
        Hub.get().changed();
    }

    private void addAudio(String peer) {
        audioPeers.add(peer);
        if (!audioRunning) startAudio();
        Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "system", "on", true));
        Hub.get().changed();
    }

    /** Stop encoding when nobody watches, but keep Android's capture permission for the next request. */
    private void maybeStop() {
        if (viewers.isEmpty() && encoder != null) stopVideo();
        if (audioPeers.isEmpty()) audioRunning = false;
        if (viewers.isEmpty() && audioPeers.isEmpty()) stopSelf(); // clears the notification
    }

    private void startVideo() throws Exception {
        int[] s = Core.screen(this);
        // Try the full screen first, then smaller sizes / plainer settings until the device encoder accepts one.
        int[] limits = {1920, 1280};
        Exception last = null;
        for (int limit : limits) {
            for (int attempt = 0; attempt < 2; attempt++) {
                double scale = Math.min(1.0, (double) limit / Math.max(s[0], s[1]));
                width = Math.max(16, ((int) (s[0] * scale)) / 16 * 16);
                height = Math.max(16, ((int) (s[1] * scale)) / 16 * 16);
                MediaFormat f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height);
                f.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
                f.setInteger(MediaFormat.KEY_BIT_RATE, limit >= 1920 ? 8_000_000 : 5_000_000);
                f.setInteger(MediaFormat.KEY_FRAME_RATE, 30);
                f.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
                if (attempt == 0) {
                    f.setInteger(MediaFormat.KEY_PROFILE, MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline);
                    f.setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000L);
                }
                MediaCodec c = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC);
                try {
                    MediaCodecInfo.VideoCapabilities caps = c.getCodecInfo().getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).getVideoCapabilities();
                    if (!caps.isSizeSupported(width, height)) throw new IllegalArgumentException("size " + width + "x" + height + " unsupported");
                    c.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
                    encoder = c;
                    lastFormat = f;
                    android.util.Log.i("TrinixUltra", "encoder " + c.getName() + " " + width + "x" + height + " attempt " + attempt);
                    break;
                } catch (Exception e) {
                    android.util.Log.w("TrinixUltra", "encoder config " + width + "x" + height + " attempt " + attempt + ": " + e);
                    last = e;
                    c.release();
                }
            }
            if (encoder != null) break;
        }
        if (encoder == null) throw last != null ? last : new IllegalStateException("No usable video encoder");
        // configure() happened above; callbacks must be set before configure on some devices, so reconfigure cleanly.
        encoder.reset();
        encoder.setCallback(new MediaCodec.Callback() {
            @Override public void onInputBufferAvailable(MediaCodec c, int i) {}
            @Override public void onOutputBufferAvailable(MediaCodec c, int i, MediaCodec.BufferInfo info) {
                try {
                    ByteBuffer out = c.getOutputBuffer(i);
                    if (out != null && info.size > 0) {
                        byte[] b = new byte[info.size];
                        out.position(info.offset); out.get(b, 0, info.size);
                        if ((info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0) headers = b;
                        else {
                            boolean key = (info.flags & MediaCodec.BUFFER_FLAG_KEY_FRAME) != 0;
                            if (key && headers.length > 0) { byte[] all = new byte[headers.length + b.length]; System.arraycopy(headers, 0, all, 0, headers.length); System.arraycopy(b, 0, all, headers.length, b.length); b = all; }
                            byte[] frame = Proto.video(stream, (System.nanoTime() - started) / 1000, key, b, 0, b.length);
                            for (String p : viewers.keySet()) Core.send(p, Core.VIDEO, frame);
                        }
                    }
                    c.releaseOutputBuffer(i, false);
                } catch (Exception ignored) {}
            }
            @Override public void onError(MediaCodec c, MediaCodec.CodecException e) {
                if (!encoderFailed) { encoderFailed = true; android.util.Log.w("TrinixUltra", "encoder error", e); }
            }
            @Override public void onOutputFormatChanged(MediaCodec c, MediaFormat format) {
                try {
                    ByteArrayOutputStream h = new ByteArrayOutputStream();
                    for (String k : new String[]{"csd-0", "csd-1"}) { ByteBuffer v = format.getByteBuffer(k); if (v != null) { byte[] d = new byte[v.remaining()]; v.duplicate().get(d); h.write(d); } }
                    headers = h.toByteArray();
                } catch (Exception ignored) {}
            }
        }, worker);
        encoder.configure(lastFormat, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        surface = encoder.createInputSurface();
        encoder.start();
        started = System.nanoTime();
        display = projection.createVirtualDisplay("Trinix Ultra", width, height, getResources().getDisplayMetrics().densityDpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, surface, null, worker);
    }

    private void stopVideo() {
        if (display != null) { display.release(); display = null; }
        if (encoder != null) { try { encoder.stop(); } catch (Exception ignored) {} encoder.release(); encoder = null; }
        if (surface != null) { surface.release(); surface = null; }
    }

    private void startAudio() {
        audioRunning = true;
        new Thread(() -> {
            AudioRecord rec = null;
            try {
                AudioPlaybackCaptureConfiguration cfg = new AudioPlaybackCaptureConfiguration.Builder(projection)
                        .addMatchingUsage(AudioAttributes.USAGE_MEDIA).addMatchingUsage(AudioAttributes.USAGE_GAME).addMatchingUsage(AudioAttributes.USAGE_UNKNOWN).build();
                int rate = 48000;
                AudioFormat fmt = new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_IN_STEREO).build();
                rec = new AudioRecord.Builder().setAudioFormat(fmt).setBufferSizeInBytes(3840 * 8).setAudioPlaybackCaptureConfig(cfg).build();
                rec.startRecording();
                byte[] buf = new byte[3840]; // 20 ms stereo
                while (audioRunning && !audioPeers.isEmpty()) {
                    int n = rec.read(buf, 0, buf.length);
                    if (n <= 0) continue;
                    byte[] frame = Proto.audio(0, rate, 2, buf, n);
                    for (String p : audioPeers) Core.send(p, Core.AUDIO, frame);
                }
            } catch (SecurityException e) {
                for (String p : audioPeers) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "system", "on", false, "error", "Allow microphone access in Trinix Ultra (Android requires it to capture sound)"));
                audioPeers.clear();
            } catch (Exception e) {
                for (String p : audioPeers) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "system", "on", false, "error", "Sound capture unavailable: " + e.getMessage()));
                audioPeers.clear();
            } finally {
                if (rec != null) { try { rec.stop(); } catch (Exception ignored) {} rec.release(); }
                audioRunning = false;
            }
        }, "txu-sys-audio").start();
    }

    @Override public void onDestroy() {
        instance = null;
        stopForeground(STOP_FOREGROUND_REMOVE);
        audioRunning = false;
        for (String p : viewers.keySet()) Proto.ctrl(p, Proto.o("t", "view_stop", "reason", "The tablet stopped sharing"));
        for (String p : audioPeers) Proto.ctrl(p, Proto.o("t", "audio_state", "source", "system", "on", false));
        viewers.clear(); audioPeers.clear();
        Handler w = worker;
        w.post(() -> { stopVideo(); if (projection != null) { projection.stop(); projection = null; } thread.quitSafely(); });
        Hub.get().changed();
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent i) { return null; }
}
