package com.trinixultra.app;

import android.content.Context;
import android.os.Build;
import android.util.DisplayMetrics;
import android.view.WindowManager;

/** JNI bridge to the shared Rust core (crates/android-jni). */
public final class Core {
    static { System.loadLibrary("txu"); }

    // Frame kinds (see docs/PROTOCOL.md).
    public static final int CTRL = 1, INPUT = 2, VIDEO = 3, AUDIO = 4, FILE = 5, CLIP_IMAGE = 6;

    static native String nativeStart(String dataDir, String name, int w, int h, float density);
    static native byte[] nativePoll(long timeoutMs);
    static native boolean nativeSend(String peer, int kind, byte[] data);
    static native boolean nativeSendOrdered(String peer, int kind, byte[] data);
    static native String nativeId();
    static native String nativePeers();
    static native String nativeDesk();
    static native String nativeNearby();
    static native String nativeOpenPairing();
    static native void nativeClosePairing();
    static native void nativePair(String addr, String code);
    static native void nativeForget(String id);
    static native void nativeScan();
    static native void nativeSetPermissions(String id, String json);
    static native void nativeSetCard(String json);
    static native void nativeSnap(String id);
    static native void nativeSetRole(String id, String role, String host);
    static native void nativeSetName(String name);
    static native void nativeSetPaused(String id, boolean paused);
    static native void nativeSetEdge(String id, boolean on);
    static native void nativeSetScreen(int w, int h, float density);
    static native String nativeLocalIp();
    static native boolean nativeConnected(String id);

    private static volatile boolean started;
    public static volatile String id = "";

    /** Start the node once per process and begin dispatching events to {@link Hub}. */
    public static synchronized void start(Context c) {
        if (started) return;
        String name = c.getSharedPreferences("txu", 0).getString("name", defaultName());
        int[] s = screen(c);
        float density = c.getResources().getDisplayMetrics().density;
        String r = nativeStart(c.getFilesDir().getAbsolutePath(), name, s[0], s[1], density);
        if (r == null || r.startsWith("error:")) throw new IllegalStateException(r);
        id = r;
        started = true;
        Hub.get().attach(c.getApplicationContext());
        Thread t = new Thread(() -> {
            while (true) {
                byte[] ev = nativePoll(1000);
                if (ev != null && ev.length > 0) Hub.get().onEvent(ev);
            }
        }, "txu-events");
        t.setDaemon(true);
        t.start();
    }

    public static boolean isStarted() { return started; }

    static String defaultName() {
        String m = Build.MODEL == null ? "Android" : Build.MODEL;
        String b = Build.MANUFACTURER == null ? "" : Build.MANUFACTURER;
        return (m.toLowerCase().startsWith(b.toLowerCase()) ? m : (b.isEmpty() ? m : cap(b) + " " + m)).trim();
    }

    static String cap(String s) { return s.isEmpty() ? s : Character.toUpperCase(s.charAt(0)) + s.substring(1); }

    /** Real screen size in pixels for the current orientation. */
    static int[] screen(Context c) {
        WindowManager wm = (WindowManager) c.getSystemService(Context.WINDOW_SERVICE);
        DisplayMetrics m = new DisplayMetrics();
        wm.getDefaultDisplay().getRealMetrics(m);
        return new int[]{m.widthPixels, m.heightPixels};
    }

    public static boolean send(String peer, int kind, byte[] data) {
        return started && nativeSend(peer, kind, data);
    }
}
