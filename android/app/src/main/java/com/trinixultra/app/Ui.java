package com.trinixultra.app;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.View;
import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Small view helpers so every screen shares the navy/purple/gold look. */
final class Ui {
    static final int BG = Color.rgb(17, 17, 17), PANEL = Color.rgb(24, 24, 24), CARD = Color.rgb(46, 46, 46), CARD_OFF = Color.rgb(30, 30, 30),
            GOLD = Color.rgb(226, 226, 226), CYAN = Color.rgb(200, 200, 200), MUTED = Color.rgb(140, 140, 140), BUTTON = Color.rgb(38, 38, 38), GREEN = Color.rgb(130, 200, 140),
            TILE = Color.rgb(31, 31, 31), LOCAL = Color.rgb(70, 70, 70);

    static int dp(Context c, float v) { return Math.round(v * c.getResources().getDisplayMetrics().density); }

    static TextView text(Context c, String s, float size, int color) {
        TextView t = new TextView(c);
        t.setText(s); t.setTextSize(size); t.setTextColor(color);
        return t;
    }

    static TextView title(Context c, String s) { TextView t = text(c, s, 22, Color.WHITE); t.setTypeface(Typeface.DEFAULT_BOLD); return t; }

    static TextView heading(Context c, String s) {
        TextView t = text(c, s, 15, Color.WHITE); t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setPadding(0, dp(c, 16), 0, dp(c, 6));
        return t;
    }

    static Drawable icon(Context c, int res, int color, int sizeDp) {
        Drawable d = c.getDrawable(res).mutate();
        d.setTint(color);
        int px = dp(c, sizeDp);
        d.setBounds(0, 0, px, px);
        return d;
    }

    static Button button(Context c, int iconRes, String s, boolean active, View.OnClickListener l) {
        Button b = button(c, s, active, l);
        b.setCompoundDrawablesRelative(icon(c, iconRes, Color.WHITE, 20), null, null, null);
        b.setCompoundDrawablePadding(dp(c, 8));
        return b;
    }

    static ImageView image(Context c, int res, int color, int sizeDp) {
        ImageView v = new ImageView(c);
        v.setImageResource(res);
        v.setImageTintList(ColorStateList.valueOf(color));
        v.setLayoutParams(new LinearLayout.LayoutParams(dp(c, sizeDp), dp(c, sizeDp)));
        return v;
    }

    /** Icon + text on one line. */
    static LinearLayout iconText(Context c, int res, String s, float size, int color) {
        LinearLayout r = row(c);
        ImageView i = image(c, res, color, Math.round(size * 1.4f));
        r.addView(i);
        TextView t = text(c, s, size, color);
        t.setPadding(dp(c, 8), 0, 0, 0);
        r.addView(t, new LinearLayout.LayoutParams(0, -2, 1));
        return r;
    }

    static int deviceIcon(String kind) { return "android".equals(kind) ? R.drawable.ic_tablet : R.drawable.ic_laptop; }

    static Button button(Context c, String s, boolean active, View.OnClickListener l) {
        Button b = new Button(c);
        b.setText(s); b.setAllCaps(false); b.setTextColor(Color.WHITE); b.setTextSize(15);
        GradientDrawable d = new GradientDrawable();
        d.setColor(active ? CARD : BUTTON); d.setCornerRadius(dp(c, 10));
        b.setBackground(d);
        b.setPadding(dp(c, 14), dp(c, 10), dp(c, 14), dp(c, 10));
        b.setOnClickListener(l);
        b.setMinWidth(dp(c, 160));
        b.setLayoutParams(new LinearLayout.LayoutParams(-2, -2));
        return b;
    }

    static LinearLayout column(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    static LinearLayout row(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.HORIZONTAL);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }

    static View panel(Context c, View child) {
        LinearLayout p = column(c);
        GradientDrawable d = new GradientDrawable();
        d.setColor(PANEL); d.setCornerRadius(dp(c, 14));
        p.setBackground(d);
        int pad = dp(c, 16);
        p.setPadding(pad, pad, pad, pad);
        p.addView(child);
        return p;
    }

    static LinearLayout.LayoutParams fill(Context c, int marginDp) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, -2);
        p.setMargins(0, dp(c, marginDp), 0, 0);
        return p;
    }

    /** Content-sized (not full width), with a top margin. */
    static LinearLayout.LayoutParams wrap(Context c, int marginDp) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-2, -2);
        p.setMargins(0, dp(c, marginDp), 0, 0);
        return p;
    }

    static LinearLayout.LayoutParams weight(Context c) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(0, -2, 1);
        p.setMargins(dp(c, 4), dp(c, 4), dp(c, 4), dp(c, 4));
        return p;
    }

    /** Small on/off switch (drawn, not interactive by itself). */
    static View switchView(Context c, boolean on, boolean enabled) {
        FrameLayout f = new FrameLayout(c);
        GradientDrawable track = new GradientDrawable();
        track.setColor(on ? (enabled ? Color.rgb(230, 230, 230) : Color.rgb(90, 90, 90)) : Color.rgb(60, 60, 60));
        track.setCornerRadius(dp(c, 13));
        f.setBackground(track);
        View knob = new View(c);
        GradientDrawable k = new GradientDrawable();
        k.setShape(GradientDrawable.OVAL);
        k.setColor(on ? Color.rgb(25, 25, 25) : Color.rgb(170, 170, 170));
        knob.setBackground(k);
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(dp(c, 20), dp(c, 20), Gravity.CENTER_VERTICAL | (on ? Gravity.END : Gravity.START));
        lp.setMargins(dp(c, 3), 0, dp(c, 3), 0);
        f.addView(knob, lp);
        f.setLayoutParams(new LinearLayout.LayoutParams(dp(c, 46), dp(c, 26)));
        return f;
    }

    /** Feature tile with an on/off switch. When unavailable it is dimmed and shows why. */
    static View tile(Context c, int icon, String title, String desc, boolean on, String unavailable, View.OnClickListener l) {
        boolean enabled = unavailable == null;
        LinearLayout t = column(c);
        GradientDrawable d = new GradientDrawable();
        d.setColor(on ? CARD : TILE); d.setCornerRadius(dp(c, 14));
        d.setStroke(dp(c, 1), on ? 0x46FFFFFF : 0x14FFFFFF);
        t.setBackground(d);
        int p = dp(c, 14);
        t.setPadding(p, p, p, p);
        LinearLayout top = row(c);
        top.addView(image(c, icon, enabled ? Color.WHITE : MUTED, 30));
        top.addView(new View(c), new LinearLayout.LayoutParams(0, 1, 1));
        top.addView(switchView(c, on, enabled));
        t.addView(top);
        TextView h = text(c, title, 17, enabled ? Color.WHITE : MUTED); h.setTypeface(Typeface.DEFAULT_BOLD);
        h.setPadding(0, dp(c, 10), 0, dp(c, 2));
        t.addView(h);
        t.addView(text(c, enabled ? desc : unavailable, 12.5f, enabled ? MUTED : Color.rgb(200, 150, 90)));
        t.setClickable(enabled);
        if (enabled) t.setOnClickListener(l);
        return t;
    }

    /** Old signature kept for callers: available unless disabled. */
    static View tile(Context c, int icon, String title, String desc, boolean on, boolean enabled, View.OnClickListener l) {
        return tile(c, icon, title, desc, on, enabled ? null : "Not available right now", l);
    }

    /** Wide section card with a switch; dimmed with a reason when unavailable. */
    static View section(Context c, int icon, String title, String desc, boolean on, String unavailable, View.OnClickListener l) {
        boolean enabled = unavailable == null;
        LinearLayout t = row(c);
        t.setGravity(Gravity.TOP);
        GradientDrawable d = new GradientDrawable();
        d.setColor(on ? CARD : TILE); d.setCornerRadius(dp(c, 14));
        d.setStroke(dp(c, 1), on ? 0x46FFFFFF : 0x14FFFFFF);
        t.setBackground(d);
        int p = dp(c, 16);
        t.setPadding(p, p, p, p);
        t.addView(image(c, icon, enabled ? Color.WHITE : MUTED, 28));
        LinearLayout body = column(c);
        body.setPadding(dp(c, 14), 0, dp(c, 10), 0);
        TextView h = text(c, title, 17, enabled ? Color.WHITE : MUTED); h.setTypeface(Typeface.DEFAULT_BOLD);
        body.addView(h);
        body.addView(text(c, enabled ? desc : unavailable, 13, enabled ? MUTED : Color.rgb(200, 150, 90)));
        t.addView(body, new LinearLayout.LayoutParams(0, -2, 1));
        t.addView(switchView(c, on, enabled));
        if (enabled) t.setOnClickListener(l);
        return t;
    }

    /** Sub-option row with a switch. */
    static View subRow(Context c, String title, String desc, boolean on, String unavailable, View.OnClickListener l) {
        boolean enabled = unavailable == null;
        LinearLayout t = row(c);
        int p = dp(c, 10);
        t.setPadding(p, p, p, p);
        LinearLayout body = column(c);
        body.addView(text(c, title, 15.5f, enabled ? Color.WHITE : MUTED));
        body.addView(text(c, enabled ? desc : unavailable, 12.5f, enabled ? MUTED : Color.rgb(200, 150, 90)));
        t.addView(body, new LinearLayout.LayoutParams(0, -2, 1));
        t.addView(switchView(c, on, enabled));
        if (enabled) t.setOnClickListener(l);
        return t;
    }

    /** Two tiles per row. */
    static LinearLayout tiles(Context c, View... views) {
        LinearLayout col = column(c);
        for (int i = 0; i < views.length; i += 2) {
            LinearLayout r = row(c);
            r.setGravity(Gravity.TOP);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -1, 1);
            lp.setMargins(dp(c, 5), dp(c, 5), dp(c, 5), dp(c, 5));
            r.addView(views[i], lp);
            if (i + 1 < views.length) {
                LinearLayout.LayoutParams lp2 = new LinearLayout.LayoutParams(0, -1, 1);
                lp2.setMargins(dp(c, 5), dp(c, 5), dp(c, 5), dp(c, 5));
                r.addView(views[i + 1], lp2);
            } else r.addView(new View(c), new LinearLayout.LayoutParams(0, 0, 1));
            col.addView(r);
        }
        return col;
    }


}
