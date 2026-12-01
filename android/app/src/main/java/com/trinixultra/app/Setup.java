package com.trinixultra.app;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.provider.Settings;
import android.view.inputmethod.InputMethodInfo;
import android.view.inputmethod.InputMethodManager;
import java.util.ArrayList;
import java.util.List;

/**
 * One "Finish setup" button walks through whatever is still missing. If the
 * app was granted WRITE_SECURE_SETTINGS once over adb, it switches the
 * accessibility service and keyboard on by itself, and swaps the keyboard
 * automatically while a PC is typing (Android 10-12).
 */
final class Setup {
    static final String SERVICE = "com.trinixultra.app/com.trinixultra.app.InputService";
    static final String IME = "com.trinixultra.app/.TrinixKeyboard";

    static boolean canWriteSecure(Context c) { return c.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED; }
    static boolean micOk(Context c) { return c.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED; }
    static boolean needsKeyboard() { return Build.VERSION.SDK_INT < 33; }

    static boolean keyboardEnabled(Context c) {
        InputMethodManager imm = (InputMethodManager) c.getSystemService(Context.INPUT_METHOD_SERVICE);
        for (InputMethodInfo i : imm.getEnabledInputMethodList()) if (i.getPackageName().equals(c.getPackageName())) return true;
        return false;
    }

    static List<String> missing(Context c) {
        List<String> m = new ArrayList<>();
        if (!InputService.enabled()) m.add("control");
        if (needsKeyboard() && !keyboardEnabled(c)) m.add("keyboard");
        if (!micOk(c)) m.add("mic");
        return m;
    }

    /** Do (or open) the next missing step. */
    static void next(Activity a) {
        List<String> m = missing(a);
        if (m.isEmpty()) return;
        switch (m.get(0)) {
            case "mic":
                a.requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA}, 1);
                break;
            case "control":
                if (canWriteSecure(a)) {
                    String cur = Settings.Secure.getString(a.getContentResolver(), Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
                    String v = (cur == null || cur.isEmpty()) ? SERVICE : (cur.contains(SERVICE) ? cur : cur + ":" + SERVICE);
                    Settings.Secure.putString(a.getContentResolver(), Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES, v);
                    Settings.Secure.putInt(a.getContentResolver(), Settings.Secure.ACCESSIBILITY_ENABLED, 1);
                } else {
                    Hub.get().toast("Find \"Trinix Ultra control\" in the list and switch it on");
                    a.startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS));
                }
                break;
            case "keyboard":
                if (canWriteSecure(a)) {
                    String cur = Settings.Secure.getString(a.getContentResolver(), Settings.Secure.ENABLED_INPUT_METHODS);
                    if (cur == null || !cur.contains(IME)) Settings.Secure.putString(a.getContentResolver(), Settings.Secure.ENABLED_INPUT_METHODS, (cur == null || cur.isEmpty()) ? IME : cur + ":" + IME);
                } else {
                    Hub.get().toast("Switch on \"Trinix Ultra keyboard\" (your normal keyboard stays the default)");
                    a.startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS));
                }
                break;
            default: break;
        }
    }

    // ---- automatic keyboard swap while a PC types (Android 10-12)
    private static String previousIme;

    static void pcTypingStarted(Context c) {
        if (!needsKeyboard() || !canWriteSecure(c)) return;
        String cur = Settings.Secure.getString(c.getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD);
        if (cur == null || cur.equals(IME)) return;
        previousIme = cur;
        Settings.Secure.putString(c.getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD, IME);
    }

    static void pcTypingStopped(Context c) {
        if (previousIme == null || !canWriteSecure(c)) return;
        Settings.Secure.putString(c.getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD, previousIme);
        previousIme = null;
    }
}
