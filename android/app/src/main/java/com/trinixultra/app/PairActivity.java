package com.trinixultra.app;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import org.json.JSONArray;
import org.json.JSONObject;

/** Pair with another device: show a code here, or type/scan the other device's code. */
public final class PairActivity extends Activity {
    LinearLayout nearbyList;
    EditText addr, code;
    TextView result, shown;
    final Runnable refresh = this::refresh;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Core.start(this);
        ScrollView s = new ScrollView(this);
        LinearLayout col = Ui.column(this);
        int pad = Ui.dp(this, 18);
        col.setPadding(pad, pad, pad, pad);
        s.addView(col);
        col.addView(Ui.title(this, "Add a device"));

        col.addView(Ui.heading(this, "Pair with your PC"));
        col.addView(Ui.text(this, "On the PC open Trinix Ultra, choose Add device, then Show pairing code. Then scan its QR code, or pick it below and type the code.", 13, Ui.MUTED));
        col.addView(Ui.button(this, R.drawable.ic_qr, "Scan QR code", true, v -> startActivityForResult(new Intent(this, ScannerActivity.class), 3)), Ui.fill(this, 8));
        nearbyList = Ui.column(this);
        col.addView(nearbyList, Ui.fill(this, 8));
        addr = new EditText(this);
        addr.setHint("PC address, e.g. 192.168.1.20");
        addr.setTextColor(android.graphics.Color.WHITE); addr.setHintTextColor(Ui.MUTED);
        addr.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        col.addView(addr);
        code = new EditText(this);
        code.setHint("6-digit code");
        code.setTextColor(android.graphics.Color.WHITE); code.setHintTextColor(Ui.MUTED);
        code.setInputType(InputType.TYPE_CLASS_NUMBER);
        col.addView(code);
        col.addView(Ui.button(this, "Pair", true, v -> pair(addr.getText().toString().trim(), code.getText().toString().replaceAll("\\D", ""))), Ui.fill(this, 6));
        result = Ui.text(this, "", 14, Ui.MUTED);
        col.addView(result, Ui.fill(this, 8));

        col.addView(Ui.heading(this, "Or show a code on this tablet"));
        col.addView(Ui.text(this, "Useful for pairing with another tablet or phone. Type it on the other device.", 13, Ui.MUTED));
        shown = Ui.text(this, "", 40, Ui.GOLD);
        shown.setTypeface(Typeface.DEFAULT_BOLD);
        col.addView(Ui.button(this, "Show pairing code", false, v -> {
            String c = Core.nativeOpenPairing();
            shown.setText(c.substring(0, 3) + " " + c.substring(3) + "\n");
            shown.append(Ui.text(this, "", 1, 0).getText());
            result.setText("This tablet: " + Core.nativeLocalIp() + " · valid for 3 minutes");
        }), Ui.fill(this, 6));
        col.addView(shown);
        setContentView(s);
        Core.nativeScan();
        String uri = getIntent().getStringExtra("uri");
        if (uri != null) fromUri(uri);
    }

    @Override protected void onResume() { super.onResume(); Hub.get().listeners.add(refresh); Hub.get().pairResult = null; refresh(); }
    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }
    @Override protected void onDestroy() { Core.nativeClosePairing(); super.onDestroy(); }

    void pair(String a, String c) {
        if (a.isEmpty() || c.length() != 6) { result.setText("Enter the PC's address and the 6-digit code"); return; }
        result.setTextColor(Ui.MUTED);
        result.setText("Pairing…");
        Hub.get().pairResult = null;
        Core.nativePair(a, c);
    }

    void fromUri(String s) {
        try {
            Uri u = Uri.parse(s);
            String a = u.getQueryParameter("a"), c = u.getQueryParameter("c");
            if (a != null && c != null) { addr.setText(a); code.setText(c); pair(a, c); }
        } catch (Exception e) { result.setText("That QR code isn't a Trinix Ultra pairing code"); }
    }

    void refresh() {
        nearbyList.removeAllViews();
        JSONArray n = Hub.get().nearby;
        for (int i = 0; i < n.length(); i++) {
            JSONObject d = n.optJSONObject(i);
            String a = d.optString("addr");
            nearbyList.addView(Ui.button(this, Ui.deviceIcon(d.optString("kind")), d.optString("name") + " · " + a, a.equals(addr.getText().toString()), v -> { addr.setText(a); code.requestFocus(); refresh(); }), Ui.fill(this, 4));
        }
        if (n.length() == 0) nearbyList.addView(Ui.text(this, "Looking for devices on this Wi-Fi…", 13, Ui.MUTED));
        JSONObject r = Hub.get().pairResult;
        if (r != null) {
            boolean ok = r.optBoolean("ok");
            result.setTextColor(ok ? Ui.GREEN : 0xFFFF8080);
            result.setText(ok ? "Paired! Place it on your desk." : r.optString("message"));
            if (ok) result.postDelayed(this::finish, 900);
        }
    }

    @Override protected void onActivityResult(int req, int code, Intent data) {
        super.onActivityResult(req, code, data);
        if (req == 3 && code == RESULT_OK && data != null) fromUri(data.getStringExtra("qr"));
    }
}
