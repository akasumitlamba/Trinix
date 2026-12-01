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

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("desk", "Desk connection", NotificationManager.IMPORTANCE_MIN));
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        Notification n = new Notification.Builder(this, "desk").setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
                .setContentTitle("Trinix Ultra").setContentText("On your desk · ready for your devices").setContentIntent(open).setOngoing(true).build();
        startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
        return START_STICKY;
    }

    @Override public void onDestroy() {
        if (multicast != null && multicast.isHeld()) multicast.release();
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) { return null; }
}
