package com.trinixultra.app;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** Home: one setup button (if needed), what's happening right now, and your devices. */
public final class MainActivity extends Activity {
    LinearLayout setup, live, devices;
    TextView subtitle;
    final Runnable refresh = this::refresh;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        try { Core.start(this); } catch (Exception e) { android.util.Log.e("TrinixUltra", "start", e); }
        CoreService.start(this);
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 2);
        ScrollView scroll = new ScrollView(this);
        LinearLayout col = Ui.column(this);
        int pad = Ui.dp(this, 18);
        col.setPadding(pad, pad, pad, pad);
        scroll.addView(col);

        LinearLayout head = Ui.row(this);
        TextView t = Ui.title(this, "Trinix Ultra");
        t.setTextColor(Ui.GOLD);
        head.addView(t, new LinearLayout.LayoutParams(0, -2, 1));
        head.addView(Ui.button(this, R.drawable.ic_arrange, "Arrange", false, v -> startActivity(new Intent(this, ArrangeActivity.class))));
        LinearLayout.LayoutParams gap = new LinearLayout.LayoutParams(-2, -2);
        gap.setMargins(Ui.dp(this, 8), 0, 0, 0);
        head.addView(Ui.button(this, R.drawable.ic_add, "Add device", true, v -> startActivity(new Intent(this, PairActivity.class))), gap);
        col.addView(head);
        subtitle = Ui.text(this, "", 13, Ui.MUTED);
        col.addView(subtitle);
        setup = Ui.column(this);
        col.addView(setup, Ui.fill(this, 12));
        live = Ui.column(this);
        col.addView(live);
        col.addView(Ui.heading(this, "Your devices"));
        devices = Ui.column(this);
        col.addView(devices);
        setContentView(scroll);
        handleIntent(getIntent());
    }

    @Override protected void onNewIntent(Intent i) { super.onNewIntent(i); handleIntent(i); }

    void handleIntent(Intent i) {
        if (i != null && i.getData() != null && "txu".equals(i.getData().getScheme()))
            startActivity(new Intent(this, PairActivity.class).putExtra("uri", i.getData().toString()));
    }

    @Override protected void onResume() {
        super.onResume();
        Hub.get().listeners.add(refresh);
        int[] s = Core.screen(this);
        if (Core.isStarted()) Core.nativeSetScreen(s[0], s[1], getResources().getDisplayMetrics().density);
        refresh();
        lastSig = "";
        setup.postDelayed(refresh, 800); // settings changes land asynchronously
    }

    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }

    String lastSig = "";

    /** Everything this screen shows; rebuild only when it changes (rebuilding mid-tap loses the tap). */
    String signature() {
        StringBuilder b = new StringBuilder();
        b.append(Hub.get().peers).append(Setup.missing(this)).append(ShareService.viewers.keySet()).append(MicService.peers).append(Hub.get().inputOwner);
        for (Files.Transfer t : Files.transfers) b.append(t.id).append(t.result).append(t.size > 0 ? t.done * 100 / t.size : 0);
        return b.toString();
    }

    void refresh() {
        if (!Core.isStarted()) return;
        String sig = signature();
        if (sig.equals(lastSig)) return;
        lastSig = sig;
        subtitle.setText(getSharedPreferences("txu", 0).getString("name", Core.defaultName()) + " · " + Core.nativeLocalIp());

        setup.removeAllViews();
        List<String> missing = Setup.missing(this);
        if (!missing.isEmpty()) {
            LinearLayout s = Ui.column(this);
            s.addView(Ui.text(this, "Finish setup to use everything", 16, android.graphics.Color.WHITE));
            StringBuilder what = new StringBuilder();
            for (String m : missing) what.append(what.length() == 0 ? "" : " · ").append(m.equals("control") ? "let your PC's mouse & keyboard work here" : m.equals("keyboard") ? "typing from your PC" : "microphone & sound");
            s.addView(Ui.text(this, what.toString(), 13, Ui.MUTED));
            s.addView(Ui.button(this, "Finish setup (" + missing.size() + (missing.size() == 1 ? " step)" : " steps)"), true, v -> { Setup.next(this); setup.postDelayed(refresh, 600); }), Ui.wrap(this, 8));
            setup.addView(Ui.panel(this, s));
        }

        live.removeAllViews();
        LinearLayout l = Ui.column(this);
        boolean shown = false;
        for (String p : ShareService.viewers.keySet()) {
            shown = true;
            LinearLayout r = Ui.row(this);
            r.addView(Ui.iconText(this, R.drawable.ic_monitor, Hub.get().name(p) + " sees this screen", 14, Ui.CYAN), new LinearLayout.LayoutParams(0, -2, 1));
            r.addView(Ui.button(this, "Stop", false, v -> { ShareService.removeViewer(p); Proto.ctrl(p, Proto.o("t", "view_stop", "reason", "Stopped on the tablet")); }));
            l.addView(r);
        }
        for (String p : MicService.peers) {
            shown = true;
            LinearLayout r = Ui.row(this);
            r.addView(Ui.iconText(this, R.drawable.ic_mic, Hub.get().name(p) + " uses this microphone", 14, Ui.CYAN), new LinearLayout.LayoutParams(0, -2, 1));
            r.addView(Ui.button(this, "Stop", false, v -> { MicService.removePeer(p); Proto.ctrl(p, Proto.o("t", "audio_state", "source", "mic", "on", false)); }));
            l.addView(r);
        }
        if (Hub.get().inputOwner != null) {
            shown = true;
            l.addView(Ui.iconText(this, R.drawable.ic_mouse, Hub.get().name(Hub.get().inputOwner) + "'s keyboard and mouse are on this tablet", 14, Ui.CYAN));
        }
        int n = 0;
        for (Files.Transfer t : Files.transfers) {
            if (n++ >= 3) break;
            shown = true;
            String pct = t.size > 0 ? (t.done * 100 / t.size) + "%" : "";
            l.addView(Ui.iconText(this, t.incoming ? R.drawable.ic_download : R.drawable.ic_upload, t.name + " · " + (t.result == null ? pct : t.result), 13, t.result == null ? android.graphics.Color.WHITE : (t.ok ? Ui.GREEN : Ui.MUTED)));
        }
        if (shown) { live.addView(Ui.heading(this, "Right now")); live.addView(Ui.panel(this, l)); }

        devices.removeAllViews();
        JSONArray peers = Hub.get().peers;
        if (peers.length() == 0) devices.addView(Ui.text(this, "No devices yet. Tap Add device and scan the QR code shown by Trinix Ultra on your PC.", 14, Ui.MUTED));
        for (int i = 0; i < peers.length(); i++) {
            JSONObject p = peers.optJSONObject(i);
            String id = p.optString("id");
            boolean on = p.optBoolean("online");
            boolean paused = p.optBoolean("paused");
            LinearLayout card = Ui.row(this);
            LinearLayout info = Ui.column(this);
            info.addView(Ui.iconText(this, Ui.deviceIcon(p.optString("kind")), p.optString("name"), 18, android.graphics.Color.WHITE));
            info.addView(Ui.text(this, paused ? "disconnected" : on ? "connected · tap to use it" : "offline", 13, on && !paused ? Ui.GREEN : Ui.MUTED));
            card.addView(info, new LinearLayout.LayoutParams(0, -2, 1));
            android.view.View sw = Ui.switchView(this, !paused, true);
            sw.setOnClickListener(v -> Core.nativeSetPaused(id, !paused));
            card.addView(sw);
            android.view.View panel = Ui.panel(this, card);
            panel.setOnClickListener(v -> startActivity(new Intent(this, DeviceActivity.class).putExtra("peer", id)));
            devices.addView(panel, Ui.fill(this, 8));
        }
    }

    @Override public void onRequestPermissionsResult(int r, String[] p, int[] g) { super.onRequestPermissionsResult(r, p, g); refresh(); }
}
