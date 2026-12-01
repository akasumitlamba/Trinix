package com.trinixultra.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.IBinder;

/** Keeps the device reachable on the desk while the app is in the background. */
public final class CoreService extends Service {
    private WifiManager.MulticastLock multicast;

    public static void start(Context c) {
        try { c.startForegroundService(new Intent(c, CoreService.class)); } catch (Exception e) { android.util.Log.w("TrinixUltra", "service", e); }
    }

    @Override public void onCreate() {
        super.onCreate();
        Core.start(this);
        WifiManager wifi = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
        multicast = wifi.createMulticastLock("trinix-ultra-discovery");
        multicast.setReferenceCounted(false);
        multicast.acquire();
    }

    static final String ACTION_PAUSE_ALL = "pause_all", ACTION_RESUME_ALL = "resume_all";
    private static volatile CoreService instance;

    /** Re-render the ongoing notification (called whenever the state changes). */
    static void refresh() { CoreService s = instance; if (s != null) s.notifyStatus(); }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        instance = this;
        String action = intent == null ? null : intent.getAction();
        if (ACTION_PAUSE_ALL.equals(action) || ACTION_RESUME_ALL.equals(action)) {
            boolean pause = ACTION_PAUSE_ALL.equals(action);
            org.json.JSONArray peers = Hub.get().peers;
            for (int i = 0; i < peers.length(); i++) Core.nativeSetPaused(peers.optJSONObject(i).optString("id"), pause);
            getSharedPreferences("txu", 0).edit().putBoolean("all_paused", pause).apply();
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("desk", "Desk connection", NotificationManager.IMPORTANCE_LOW));
        startForeground(1, build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
        return START_STICKY;
    }

    void notifyStatus() { getSystemService(NotificationManager.class).notify(1, build()); }

    Notification build() {
        org.json.JSONArray peers = Hub.get().peers;
        StringBuilder on = new StringBuilder();
        int paused = 0;
        for (int i = 0; i < peers.length(); i++) {
            org.json.JSONObject p = peers.optJSONObject(i);
            if (p.optBoolean("paused")) paused++;
            else if (p.optBoolean("online")) on.append(on.length() == 0 ? "" : ", ").append(p.optString("name"));
        }
        boolean allPaused = peers.length() > 0 && paused == peers.length();
        String text = allPaused ? "Disconnected from all devices" : on.length() > 0 ? "Connected to " + on : "Waiting for your devices";
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        String act = allPaused ? ACTION_RESUME_ALL : ACTION_PAUSE_ALL;
        PendingIntent toggle = PendingIntent.getService(this, 5, new Intent(this, CoreService.class).setAction(act), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Builder(this, "desk").setSmallIcon(R.drawable.ic_laptop)
                .setContentTitle("Trinix Ultra").setContentText(text).setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
                .addAction(new Notification.Action.Builder(null, allPaused ? "Reconnect" : "Disconnect all", toggle).build())
                .addAction(new Notification.Action.Builder(null, "Open", open).build()).build();
    }

    @Override public void onDestroy() {
        instance = null;
        if (multicast != null && multicast.isHeld()) multicast.release();
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) { return null; }
}
