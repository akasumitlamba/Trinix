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

    static LinearLayout.LayoutParams weight(Context c) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(0, -2, 1);
        p.setMargins(dp(c, 4), dp(c, 4), dp(c, 4), dp(c, 4));
        return p;
    }

    /** Big mode tile: icon + title + one-line description, gold outline when on. */
    static View tile(Context c, int icon, String title, String desc, boolean on, boolean enabled, View.OnClickListener l) {
        LinearLayout t = column(c);
        GradientDrawable d = new GradientDrawable();
        d.setColor(on ? CARD : TILE); d.setCornerRadius(dp(c, 14));
        if (on) d.setStroke(dp(c, 2), GOLD);
        t.setBackground(d);
        int p = dp(c, 14);
        t.setPadding(p, p, p, p);
        LinearLayout top = row(c);
        top.addView(image(c, icon, on ? GOLD : Color.WHITE, 30));
        top.addView(new View(c), new LinearLayout.LayoutParams(0, 1, 1));
        if (on) {
            TextView pill = text(c, "ON", 11.5f, Color.rgb(20, 20, 20));
            pill.setTypeface(Typeface.DEFAULT_BOLD);
            GradientDrawable pd = new GradientDrawable(); pd.setColor(GOLD); pd.setCornerRadius(dp(c, 10));
            pill.setBackground(pd); pill.setPadding(dp(c, 10), dp(c, 2), dp(c, 10), dp(c, 2));
            top.addView(pill);
        }
        t.addView(top);
        TextView h = text(c, title, 17, Color.WHITE); h.setTypeface(Typeface.DEFAULT_BOLD);
        h.setPadding(0, dp(c, 10), 0, dp(c, 2));
        t.addView(h);
        t.addView(text(c, desc, 12.5f, MUTED));
        t.setAlpha(enabled ? 1f : 0.45f);
        t.setClickable(enabled);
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
