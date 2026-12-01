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
    EditText addr;
    final EditText[] digits = new EditText[6];
    TextView result;
    LinearLayout shownBoxes;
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
        col.addView(Ui.button(this, R.drawable.ic_qr, "Scan QR code", true, v -> startActivityForResult(new Intent(this, ScannerActivity.class), 3)), Ui.wrap(this, 8));
        nearbyList = Ui.column(this);
        col.addView(nearbyList, Ui.fill(this, 8));
        addr = new EditText(this);
        addr.setHint("PC address, e.g. 192.168.1.20");
        addr.setTextColor(android.graphics.Color.WHITE); addr.setHintTextColor(Ui.MUTED);
        addr.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        col.addView(addr);
        col.addView(Ui.text(this, "6-digit code", 14, android.graphics.Color.WHITE), Ui.fill(this, 12));
        col.addView(digitRow(), Ui.fill(this, 6));
        col.addView(Ui.button(this, "Pair", true, v -> pair(addr.getText().toString().trim(), getCode())), Ui.wrap(this, 12));
        result = Ui.text(this, "", 14, Ui.MUTED);
        col.addView(result, Ui.fill(this, 8));

        col.addView(Ui.heading(this, "Or show a code on this tablet"));
        col.addView(Ui.text(this, "Useful for pairing with another tablet or phone. Type it on the other device.", 13, Ui.MUTED));
        shownBoxes = Ui.row(this);
        col.addView(Ui.button(this, "Show pairing code", false, v -> {
            String c = Core.nativeOpenPairing();
            shownBoxes.removeAllViews();
            for (int i = 0; i < c.length(); i++) shownBoxes.addView(box(String.valueOf(c.charAt(i)), i == 3));
            result.setText("This tablet: " + Core.nativeLocalIp() + " · valid for 3 minutes");
        }), Ui.wrap(this, 6));
        col.addView(shownBoxes, Ui.fill(this, 10));
        setContentView(s);
        Core.nativeScan();
        String uri = getIntent().getStringExtra("uri");
        if (uri != null) fromUri(uri);
    }

    @Override protected void onResume() { super.onResume(); Hub.get().listeners.add(refresh); Hub.get().pairResult = null; refresh(); }
    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }
    @Override protected void onDestroy() { Core.nativeClosePairing(); super.onDestroy(); }

    /** Six single-digit boxes: auto-advance, backspace goes back, paste fills all. */
    LinearLayout digitRow() {
        LinearLayout r = Ui.row(this);
        for (int i = 0; i < 6; i++) {
            final int idx = i;
            EditText e = new EditText(this);
            e.setInputType(InputType.TYPE_CLASS_NUMBER);
            e.setTextSize(26); e.setTextColor(android.graphics.Color.WHITE);
            e.setGravity(android.view.Gravity.CENTER);
            e.setBackground(boxBg());
            e.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 8));
            e.addTextChangedListener(new android.text.TextWatcher() {
                public void beforeTextChanged(CharSequence s, int a, int b, int c) {}
                public void onTextChanged(CharSequence s, int a, int b, int c) {}
                public void afterTextChanged(android.text.Editable ed) {
                    String d = ed.toString().replaceAll("\\D", "");
                    if (d.length() > 1) { // pasted
                        e.removeTextChangedListener(this);
                        setCode(getCode().substring(0, idx) + d);
                        e.addTextChangedListener(this);
                        return;
                    }
                    if (d.length() == 1 && idx < 5) digits[idx + 1].requestFocus();
                    if (getCode().length() == 6) pair(addr.getText().toString().trim(), getCode());
                }
            });
            e.setOnKeyListener((v, k, ev) -> {
                if (k == android.view.KeyEvent.KEYCODE_DEL && ev.getAction() == android.view.KeyEvent.ACTION_DOWN && e.getText().length() == 0 && idx > 0) {
                    digits[idx - 1].setText(""); digits[idx - 1].requestFocus(); return true;
                }
                return false;
            });
            digits[i] = e;
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(Ui.dp(this, 52), Ui.dp(this, 64));
            lp.setMargins(i == 3 ? Ui.dp(this, 16) : Ui.dp(this, 4), 0, Ui.dp(this, 4), 0);
            r.addView(e, lp);
        }
        return r;
    }

    android.graphics.drawable.GradientDrawable boxBg() {
        android.graphics.drawable.GradientDrawable d = new android.graphics.drawable.GradientDrawable();
        d.setColor(Ui.TILE); d.setCornerRadius(Ui.dp(this, 10)); d.setStroke(Ui.dp(this, 1), 0x40FFFFFF);
        return d;
    }

    TextView box(String digit, boolean gap) {
        TextView t = Ui.text(this, digit, 30, android.graphics.Color.WHITE);
        t.setGravity(android.view.Gravity.CENTER);
        t.setBackground(boxBg());
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(Ui.dp(this, 52), Ui.dp(this, 66));
        lp.setMargins(gap ? Ui.dp(this, 16) : Ui.dp(this, 4), 0, Ui.dp(this, 4), 0);
        t.setLayoutParams(lp);
        return t;
    }

    String getCode() { StringBuilder b = new StringBuilder(); for (EditText e : digits) b.append(e.getText().toString().replaceAll("\\D", "")); return b.toString(); }

    void setCode(String c) {
        String d = c.replaceAll("\\D", "");
        for (int i = 0; i < 6; i++) digits[i].setText(i < d.length() ? String.valueOf(d.charAt(i)) : "");
        digits[Math.min(5, d.length())].requestFocus();
    }

    long pairingSince;

    void pair(String a, String c) {
        if (Hub.get().pairResult == null && System.currentTimeMillis() - pairingSince < 15000) return; // already pairing
        if (a.isEmpty() || c.length() != 6) { result.setText("Enter the PC's address and the 6-digit code"); return; }
        result.setTextColor(Ui.MUTED);
        result.setText("Pairing…");
        Hub.get().pairResult = null;
        pairingSince = System.currentTimeMillis();
        Core.nativePair(a, c);
    }

    void fromUri(String s) {
        try {
            Uri u = Uri.parse(s);
            String a = u.getQueryParameter("a"), c = u.getQueryParameter("c");
            if (a != null && c != null) { addr.setText(a); setCode(c); /* filling the last box starts pairing */ }
        } catch (Exception e) { result.setText("That QR code isn't a Trinix Ultra pairing code"); }
    }

    String lastSig = "";

    void refresh() {
        String sig = String.valueOf(Hub.get().nearby) + Hub.get().pairResult + addr.getText();
        if (sig.equals(lastSig)) return;
        lastSig = sig;
        nearbyList.removeAllViews();
        JSONArray n = Hub.get().nearby;
        for (int i = 0; i < n.length(); i++) {
            JSONObject d = n.optJSONObject(i);
            String a = d.optString("addr");
            nearbyList.addView(Ui.button(this, Ui.deviceIcon(d.optString("kind")), d.optString("name") + " · " + a, a.equals(addr.getText().toString()), v -> { addr.setText(a); digits[0].requestFocus(); refresh(); }), Ui.wrap(this, 4));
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
