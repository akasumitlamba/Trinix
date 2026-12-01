package com.trinixultra.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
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

    @Override protected void onResume() { super.onResume(); Hub.get().listeners.add(refresh); lastSig = ""; build(); }
    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }

    String lastSig = "";

    void build() {
        JSONObject p = Hub.get().peer(peer);
        if (p == null) { finish(); return; }
        String sig = p.toString() + Hub.get().card(Core.id) + Hub.get().card(peer) + MicService.sendingTo(peer) + AudioOut.playing(peer, 0) + Hub.get().wanted + ViewerActivity.viewing(peer) + ShareService.isViewer(peer) + ShareService.audioPeers.contains(peer);
        if (sig.equals(lastSig)) return;
        lastSig = sig;
        col.removeAllViews();
        boolean on = p.optBoolean("online");
        String kind = p.optString("kind");
        boolean pc = !"android".equals(kind);
        JSONObject card = Hub.get().card(Core.id);
        String myRole = card == null ? "own" : card.optString("role", "own");
        boolean hostIsPeer = card != null && peer.equals(card.optString("host"));
        JSONObject caps = Hub.get().caps(peer);

        boolean paused = p.optBoolean("paused");
        LinearLayout head = Ui.row(this);
        head.addView(Ui.iconText(this, Ui.deviceIcon(kind), p.optString("name"), 22, android.graphics.Color.WHITE), new LinearLayout.LayoutParams(0, -2, 1));
        col.addView(head);
        col.addView(Ui.text(this, paused ? "Connection switched off" : on ? "Connected · switch on what you want to use" : "Offline · open Trinix Ultra on it, same Wi-Fi", 14, on && !paused ? Ui.GREEN : Ui.MUTED));
        boolean live = on && !paused;
        String off = paused ? "Connection is switched off" : "Device is offline";
        JSONObject peerCard = Hub.get().card(peer);
        boolean micOn = MicService.sendingTo(peer);
        boolean speaker = AudioOut.playing(peer, 0) || Hub.get().wanted.contains(peer + "|system");
        boolean secondOn = "second_screen".equals(myRole) && hostIsPeer;
        boolean mirrorOn = "mirror".equals(myRole) && hostIsPeer;
        boolean viewOn = ViewerActivity.viewing(peer) && !hostIsPeer;
        boolean side = "own".equals(myRole) && (card != null && card.optBoolean("edge", false));
        View t1 = Ui.tile(this, R.drawable.ic_swap, "Side by side", "Your PC's mouse crosses onto this tablet at the shared edge. Clipboard follows.", side,
                !live ? off : secondOn ? "Turn off Second screen first" : mirrorOn ? "Turn off Mirror first" : null, v -> {
                    if (side) Core.nativeSetEdge(Core.id, false);
                    else { Hub.get().setRole(Core.id, "own", ""); Core.nativeSetEdge(Core.id, true); }
                });
        View t2 = Ui.tile(this, R.drawable.ic_second_screen, "Second screen", "This tablet becomes an extra monitor of the PC. Touch to control.", secondOn,
                !live ? off : !pc ? "Only a PC can extend onto this tablet" : mirrorOn ? "Turn off Mirror first" : null,
                v -> Hub.get().setRole(Core.id, secondOn ? "own" : "second_screen", secondOn ? "" : peer));
        View t3 = Ui.tile(this, R.drawable.ic_monitor, "Remote view", "See and control its screen here, with its sound.", viewOn,
                !live ? off : !caps.optBoolean("screen") ? "This device can't share its screen" : (secondOn || mirrorOn) ? "Already showing its screen" : null,
                v -> { if (viewOn) ViewerActivity.close(peer); else startActivity(new Intent(this, ViewerActivity.class).putExtra("peer", peer)); });
        View t4 = Ui.tile(this, R.drawable.ic_cast, "Mirror its screen", "Show the PC's screen full-screen here. Touch to control.", mirrorOn,
                !live ? off : !pc ? "Only a PC can be mirrored here" : secondOn ? "Turn off Second screen first" : null,
                v -> Hub.get().setRole(Core.id, mirrorOn ? "own" : "mirror", mirrorOn ? "" : peer));
        View t5 = Ui.tile(this, R.drawable.ic_mic, "Wireless mic", "The PC uses this tablet's microphone.", micOn, !live ? off : null, v -> {
            if (micOn) { MicService.removePeer(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false)); }
            else MicService.addPeer(this, peer);
            Hub.get().rememberRoute(peer, "mic", !micOn);
            lastSig = "";
            build();
        });
        View t6 = Ui.tile(this, R.drawable.ic_speaker, "Be its speaker", "Play the PC's sound on this tablet.", speaker,
                !live ? off : caps.optJSONArray("audio_out") == null ? "This device can't send sound" : ShareService.audioPeers.contains(peer) ? "Turn off Send my sound first (it would echo)" : null, v -> { Hub.get().requestAudio(peer, "system", !speaker); Hub.get().rememberRoute(peer, "speaker", !speaker); });
        boolean soundOut = ShareService.audioPeers.contains(peer);
        View t7 = Ui.tile(this, R.drawable.ic_speaker_out, "Send my sound", "Play this tablet's sound on the PC. Android asks once to allow capture.", soundOut,
                !live ? off : speaker ? "Turn off Be its speaker first (it would echo)" : null, v -> {
                    if (soundOut) { ShareService.removeAudio(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "system", "on", false)); }
                    else ShareService.requestAudio(this, peer);
                    Hub.get().rememberRoute(peer, "sound", !soundOut);
                    lastSig = "";
                });
        col.addView(Ui.tiles(this, t1, t2, t3, t4, t5, t6, t7), Ui.fill(this, 10));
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
