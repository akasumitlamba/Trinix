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
    boolean ioOpen;

    void build() {
        JSONObject p = Hub.get().peer(peer);
        if (p == null) { finish(); return; }
        String sig = p.toString() + Hub.get().card(Core.id) + Hub.get().card(peer) + MicService.sendingTo(peer) + AudioOut.playing(peer, 0)
                + Hub.get().wanted + ViewerActivity.viewing(peer) + ShareService.isViewer(peer) + ShareService.audioPeers.contains(peer) + ioOpen + Hub.get().hostDisplay.get(peer);
        if (sig.equals(lastSig)) return;
        lastSig = sig;
        col.removeAllViews();
        String name = p.optString("name");
        boolean on = p.optBoolean("online"), paused = p.optBoolean("paused");
        boolean live = on && !paused;
        String off = paused ? "Connection is switched off" : "Device is offline";
        JSONObject caps = Hub.get().caps(peer);
        JSONObject perms = Hub.get().perms(peer);
        JSONObject mine = Hub.get().card(Core.id), theirs = Hub.get().card(peer);

        col.addView(Ui.iconText(this, Ui.deviceIcon(p.optString("kind")), name, 22, android.graphics.Color.WHITE));
        col.addView(Ui.text(this, paused ? "Disconnected (switch it on in your device list)" : on ? "Connected" : "Offline · open Trinix Ultra on it, same Wi-Fi", 14, live ? Ui.GREEN : Ui.MUTED));

        // ---- 1. Share controls & sound
        boolean edge = mine != null && mine.optBoolean("edge") && "own".equals(mine.optString("role", "own"));
        boolean clip = perms.optBoolean("clipboard", true);
        boolean lendMic = MicService.sendingTo(peer);
        boolean itsSound = AudioOut.playing(peer, 0) || Hub.get().wanted.contains(peer + "|system");
        boolean mySound = ShareService.audioPeers.contains(peer);
        boolean io = edge || lendMic || itsSound || mySound;
        col.addView(Ui.section(this, R.drawable.ic_swap, "Share controls & sound", "Keyboard, mouse, clipboard, microphone and speakers.", io, live ? null : off, v -> {
            if (io) {
                Core.nativeSetEdge(Core.id, false); Core.nativeSetEdge(peer, false);
                if (lendMic) { MicService.removePeer(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false)); Hub.get().rememberRoute(peer, "mic", false); }
                if (itsSound) { Hub.get().requestAudio(peer, "system", false); Hub.get().rememberRoute(peer, "speaker", false); }
                if (mySound) { ShareService.removeAudio(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "system", "on", false)); Hub.get().rememberRoute(peer, "sound", false); }
                ioOpen = false;
            } else {
                Hub.get().setRole(Core.id, "own", "");
                Core.nativeSetEdge(Core.id, true); Core.nativeSetEdge(peer, true);
                if (!clip) setPerm(perms, "clipboard", true);
                ioOpen = true;
            }
            lastSig = "";
        }), Ui.fill(this, 14));
        if (live && (io || ioOpen)) {
            LinearLayout rows = Ui.column(this);
            rows.setPadding(Ui.dp(this, 24), 0, 0, 0);
            rows.addView(Ui.subRow(this, "Use its keyboard & mouse here", "Move " + name + "'s pointer across the edge you share (Arrange screens).", edge, null, v -> {
                Core.nativeSetEdge(Core.id, !edge); Core.nativeSetEdge(peer, !edge); lastSig = "";
            }));
            rows.addView(Ui.subRow(this, "Clipboard", "Copy on one device, paste on the other.", clip, null, v -> { setPerm(perms, "clipboard", !clip); lastSig = ""; }));
            rows.addView(Ui.subRow(this, "Lend it my microphone", name + " can use this tablet's microphone in any app.", lendMic, null, v -> {
                if (lendMic) { MicService.removePeer(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "mic", "on", false)); }
                else MicService.addPeer(this, peer);
                Hub.get().rememberRoute(peer, "mic", !lendMic); lastSig = "";
            }));
            rows.addView(Ui.subRow(this, "Play its sound here", "Hear " + name + " on this tablet.", itsSound,
                    caps.optJSONArray("audio_out") == null ? "It can't send its sound" : mySound ? "Turn off Play my sound on it first (it would echo)" : null, v -> {
                Hub.get().requestAudio(peer, "system", !itsSound); Hub.get().rememberRoute(peer, "speaker", !itsSound); lastSig = "";
            }));
            rows.addView(Ui.subRow(this, "Play my sound on it", "Hear this tablet on " + name + ". Android asks once to allow it.", mySound,
                    itsSound ? "Turn off Play its sound here first (it would echo)" : null, v -> {
                if (mySound) { ShareService.removeAudio(peer); Proto.ctrl(peer, Proto.o("t", "audio_state", "source", "system", "on", false)); }
                else ShareService.requestAudio(this, peer);
                Hub.get().rememberRoute(peer, "sound", !mySound); lastSig = "";
            }));
            rows.addView(Ui.button(this, R.drawable.ic_arrange, "Arrange screens", false, v -> startActivity(new Intent(this, ArrangeActivity.class))), Ui.wrap(this, 8));
            col.addView(rows);
        }

        // ---- 2. Show my screen on it
        boolean casting = theirs != null && !"own".equals(theirs.optString("role", "own")) && Core.id.equals(theirs.optString("host"));
        boolean shownHere = mine != null && !"own".equals(mine.optString("role", "own")) && peer.equals(mine.optString("host"));
        col.addView(Ui.section(this, R.drawable.ic_cast, "Show my screen on " + name, "This tablet's screen opens on " + name + ", where you can control it. Android asks once to allow it.", casting,
                !live ? off : shownHere ? "It is showing its screen here right now" : null, v -> {
            Hub.get().setRole(peer, casting ? "own" : "mirror", casting ? "" : Core.id); lastSig = "";
        }), Ui.fill(this, 12));

        // ---- 3. Let it show its screen here
        boolean allow = perms.optBoolean("project", true);
        boolean extendable = caps.optBoolean("virtual_display");
        col.addView(Ui.section(this, R.drawable.ic_monitor, "Let " + name + " show its screen here",
                shownHere ? name + " is showing its screen here now. Touch works like a touchscreen." : "When " + name + " casts to this tablet, it opens full screen." + (extendable ? " " + name + " can use it as an extra display." : ""),
                allow, null, v -> { setPerm(perms, "project", !allow); if (allow && shownHere) Hub.get().setRole(Core.id, "own", ""); lastSig = ""; }), Ui.fill(this, 12));
        org.json.JSONArray modes = caps.optJSONArray("display_modes");
        if (live && allow && !casting && modes != null && modes.length() > 0) {
            String now = !shownHere ? "" : Hub.get().hostDisplay.getOrDefault(peer, "second_screen".equals(mine.optString("role")) ? "extend" : "duplicate");
            LinearLayout pick = Ui.row(this);
            pick.setPadding(Ui.dp(this, 24), 0, 0, 0);
            String[][] all = {{"extend", "Extend"}, {"duplicate", "Duplicate"}, {"only", "Second screen only"}};
            for (String[] m : all) {
                if (!modes.toString().contains("\"" + m[0] + "\"")) continue; // that PC can't do it
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
                lp.rightMargin = Ui.dp(this, 8);
                pick.addView(Ui.button(this, m[1], m[0].equals(now), v -> Proto.ctrl(peer, Proto.o("t", "display_set", "mode", m[0]))), lp);
            }
            col.addView(pick, Ui.wrap(this, 6));
        }
        if (shownHere && !ViewerActivity.viewing(peer))
            col.addView(Ui.button(this, R.drawable.ic_monitor, "Open its screen", false, v -> startActivity(new Intent(this, ViewerActivity.class).putExtra("peer", peer).putExtra("extend", "second_screen".equals(mine.optString("role"))).putExtra("byRole", true))), Ui.wrap(this, 6));

        // ---- Files
        col.addView(Ui.heading(this, "Files"));
        LinearLayout fr = Ui.row(this);
        fr.addView(Ui.button(this, R.drawable.ic_upload, "Send files…", false, v -> {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            startActivityForResult(i, 7);
        }));
        fr.addView(new View(this), new LinearLayout.LayoutParams(Ui.dp(this, 16), 1));
        boolean acc = perms.optBoolean("files", true);
        View sw = Ui.switchView(this, acc, true);
        sw.setOnClickListener(v -> { setPerm(perms, "files", !acc); lastSig = ""; });
        fr.addView(sw);
        fr.addView(Ui.text(this, "  Accept files from " + name, 14, android.graphics.Color.WHITE));
        col.addView(fr, Ui.fill(this, 4));
        col.addView(Ui.text(this, "Received files are saved in Downloads/Trinix Ultra. You can also use Share → Trinix Ultra from any app.", 12, Ui.MUTED), Ui.fill(this, 6));

        // ---- More
        col.addView(Ui.heading(this, "More"));
        col.addView(check("Let it control this tablet when it shows its screen here", !"never".equals(perms.optString("control")), v -> setPerm(perms, "control", v ? "always" : "never")));
        TextView forget = Ui.text(this, "Forget this device", 15, 0xFFFF8080);
        forget.setPadding(0, Ui.dp(this, 18), 0, Ui.dp(this, 12));
        forget.setOnClickListener(v -> new AlertDialog.Builder(this).setMessage("Forget " + name + "? You will need to pair again.")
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
