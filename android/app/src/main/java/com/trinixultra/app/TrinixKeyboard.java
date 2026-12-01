package com.trinixultra.app;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Color;
import android.inputmethodservice.InputMethodService;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Minimal keyboard that lets a paired PC type on Android 10-12 (Android 13+
 * types through the accessibility service). As the active keyboard it may also
 * read the clipboard, so the clipboard can follow focus back to the PC.
 */
public final class TrinixKeyboard extends InputMethodService {
    static volatile TrinixKeyboard current;

    @Override public void onCreate() { super.onCreate(); current = this; }
    @Override public void onDestroy() { current = null; super.onDestroy(); }

    @Override public View onCreateInputView() {
        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackgroundColor(Color.rgb(24, 24, 24));
        int pad = (int) (10 * getResources().getDisplayMetrics().density);
        bar.setPadding(pad, pad, pad, pad);
        TextView t = new TextView(this);
        t.setText("Typing from your PC keyboard · Trinix Ultra");
        t.setCompoundDrawablesRelative(Ui.icon(this, R.drawable.ic_keyboard, Ui.GOLD, 20), null, null, null);
        t.setCompoundDrawablePadding(Ui.dp(this, 8));
        t.setTextColor(Color.rgb(226, 226, 226));
        bar.addView(t, new LinearLayout.LayoutParams(0, -2, 1));
        Button sw = new Button(this);
        sw.setText("Other keyboard");
        sw.setOnClickListener(v -> {
            if (!switchToPreviousInputMethod()) ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE)).showInputMethodPicker();
        });
        bar.addView(sw);
        return bar;
    }

    /** Clipboard text, readable while this keyboard is the active input method. */
    static String readClipboard(Context c) {
        if (current == null) return null;
        try {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipData d = cm.getPrimaryClip();
            if (d == null || d.getItemCount() == 0) return null;
            CharSequence s = d.getItemAt(0).coerceToText(c);
            return s == null ? null : s.toString();
        } catch (Exception e) { return null; }
    }
}
