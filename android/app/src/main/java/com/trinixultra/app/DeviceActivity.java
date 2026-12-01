package com.trinixultra.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONObject;

/** One paired device: the same quick modes as the desktop, sound, files and permissions. */
public final class DeviceActivity extends Activity {
    String peer;
    LinearLayout col;
    final Runnable refresh = this::build;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Core.start(this);
        peer = getIntent().getStringExtra("peer");
        ScrollView s = new ScrollView(this);
        col = Ui.column(this);
        int pad = Ui.dp(this, 18);
        col.setPadding(pad, pad, pad, pad);
        s.addView(col);
        setContentView(s);
    }

    @Override protected void onResume() { super.onResume(); Hub.get().listeners.add(refresh); build(); }
    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }

    void build() {
        JSONObject p = Hub.get().peer(peer);
        if (p == null) { finish(); return; }
        col.removeAllViews();
        boolean on = p.optBoolean("online");
        String kind = p.optString("kind");
        boolean pc = !"android".equals(kind);
        JSONObject card = Hub.get().card(Core.id);
        String myRole = card == null ? "own" : card.optString("role", "own");
        boolean hostIsPeer = card != null && peer.equals(card.optString("host"));
        JSONObject caps = Hub.get().caps(peer);

        LinearLayout head = Ui.iconText(this, Ui.deviceIcon(kind), p.optString("name"), 22, android.graphics.Color.WHITE);
        col.addView(head);
        col.addView(Ui.text(this, (on ? "online" : "offline") + " · " + peer.substring(0, 8), 13, on ? Ui.GREEN : Ui.MUTED));

        col.addView(Ui.text(this, on ? "Choose how to use it" : "Offline · open Trinix Ultra on it, same Wi-Fi", 14, Ui.MUTED));
        boolean micOn = MicService.sendingTo(peer);
        boolean speaker = AudioOut.playing(peer, 0) || Hub.get().wanted.contains(peer + "|system");
        boolean side = "own".equals(myRole) && !ViewerActivity.viewing(peer);
        android.view.View t1 = Ui.tile(this, R.drawable.ic_swap, "Side by side", "Your PC's mouse crosses onto this tablet at the shared edge. Clipboard follows.", side, on, v -> {
            Hub.get().setRole(Core.id, "own", "");
            toast("Move " + p.optString("name") + "'s mouse across the edge (see Arrange) to use this tablet");
        });
        android.view.View t2 = Ui.tile(this, R.drawable.ic_second_screen, "Second screen", "This tablet becomes an extra monitor of the PC. Touch to control.", "second_screen".equals(myRole) && hostIsPeer, on && pc, v -> Hub.get().setRole(Core.id, "second_screen".equals(myRole) && hostIsPeer ? "own" : "second_screen", peer));
        android.view.View t3 = Ui.tile(this, R.drawable.ic_monitor, "Remote view", "See and control its screen here, with its sound.", ViewerActivity.viewing(peer) && !hostIsPeer, on && caps.optBoolean("screen"), v -> startActivity(new Intent(this, ViewerActivity.class).putExtra("peer", peer)));
        android.view.View t4 = Ui.tile(this, R.drawable.ic_cast, "Mirror its screen", "Show the PC's screen full-screen here. Touch to control.", "mirror".equals(myRole) && hostIsPeer, on && pc, v -> Hub.get().setRole(Core.id, "mirror".equals(myRole) && hostIsPeer ? "own" : "mirror", peer));
        android.view.View t5 = Ui.tile(this, R.drawable.ic_mic, "Wireless mic", "The PC uses this tablet's microphone.", micOn, on, v -> {
            if (micOn) { MicService.removePeer(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false)); }
            else MicService.addPeer(this, peer);
            build();
        });
        android.view.View t6 = Ui.tile(this, R.drawable.ic_speaker, "Be its speaker", "Play the PC's sound on this tablet.", speaker, on && caps.optJSONArray("audio_out") != null, v -> Hub.get().requestAudio(peer, "system", !speaker));
        col.addView(Ui.tiles(this, t1, t2, t3, t4, t5, t6), Ui.fill(this, 10));
        if (ShareService.isViewer(peer)) {
            LinearLayout r = Ui.row(this);
            r.addView(Ui.iconText(this, R.drawable.ic_monitor, "It is viewing this screen", 14, Ui.CYAN), new LinearLayout.LayoutParams(0, -2, 1));
            r.addView(Ui.button(this, "Stop", false, v -> { ShareService.removeViewer(peer); Proto.ctrl(peer, Proto.o("t", "view_stop", "reason", "Stopped on the tablet")); }));
            col.addView(r, Ui.fill(this, 8));
        }

        col.addView(Ui.heading(this, "Files"));
        col.addView(Ui.button(this, R.drawable.ic_upload, "Send files…", false, v -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            startActivityForResult(i, 7);
        }));
        col.addView(Ui.text(this, "Received files are saved in Downloads/Trinix Ultra. You can also use Share → Trinix Ultra from any app.", 12, Ui.MUTED));

        col.addView(Ui.heading(this, "More options · on this tablet, allow it to"));
        JSONObject perms = Hub.get().perms(peer);
        col.addView(check("Control this tablet", !"never".equals(perms.optString("control")), v -> setPerm(perms, "control", v ? "always" : "never")));
        col.addView(check("View this screen without asking (Android still shows its capture prompt)", "always".equals(perms.optString("view")), v -> setPerm(perms, "view", v ? "always" : "ask")));
        col.addView(check("Share clipboard", perms.optBoolean("clipboard", true), v -> setPerm(perms, "clipboard", v)));
        col.addView(check("Send files here", perms.optBoolean("files", true), v -> setPerm(perms, "files", v)));
        col.addView(check("Share sound and microphone", perms.optBoolean("audio", true), v -> setPerm(perms, "audio", v)));

        TextView forget = Ui.text(this, "Forget this device", 15, 0xFFFF8080);
        forget.setPadding(0, Ui.dp(this, 24), 0, Ui.dp(this, 12));
        forget.setOnClickListener(v -> new AlertDialog.Builder(this).setMessage("Forget " + p.optString("name") + "? You will need to pair again.")
                .setPositiveButton("Forget", (d, w) -> { Core.nativeForget(peer); finish(); }).setNegativeButton("Cancel", null).show());
        col.addView(forget);
    }

    interface Toggle { void set(boolean v); }

    CheckBox check(String label, boolean value, Toggle t) {
        CheckBox c = new CheckBox(this);
        c.setText(label); c.setTextColor(android.graphics.Color.WHITE); c.setChecked(value);
        c.setOnCheckedChangeListener((b, v) -> t.set(v));
        return c;
    }

    void setPerm(JSONObject perms, String key, Object value) {
        try { JSONObject n = new JSONObject(perms.toString()); n.put(key, value); Core.nativeSetPermissions(peer, n.toString()); } catch (Exception ignored) {}
    }

    void toast(String s) { android.widget.Toast.makeText(this, s, android.widget.Toast.LENGTH_LONG).show(); }

    @Override protected void onActivityResult(int req, int code, Intent data) {
        super.onActivityResult(req, code, data);
        if (req != 7 || code != RESULT_OK || data == null) return;
        List<Uri> uris = new ArrayList<>();
        if (data.getClipData() != null) for (int i = 0; i < data.getClipData().getItemCount(); i++) uris.add(data.getClipData().getItemAt(i).getUri());
        else if (data.getData() != null) uris.add(data.getData());
        if (!uris.isEmpty()) { Files.send(peer, uris); toast("Sending " + uris.size() + " file(s)"); }
    }
}
