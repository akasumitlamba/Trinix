package com.trinixultra.app;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.AccessibilityServiceInfo;
import android.accessibilityservice.GestureDescription;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Point;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.inputmethod.InputConnection;
import java.util.ArrayDeque;
import org.json.JSONObject;

/**
 * Applies keyboard/mouse input from a paired PC: a cursor overlay, taps and
 * drags as gestures, wheel as scrolling, keys through the input connection.
 * Used both for edge sharing (pointer crossed onto the tablet) and for remote
 * control while the PC views this screen. Based on Velixa's continuity service.
 */
public final class InputService extends AccessibilityService {
    static volatile InputService instance;
    final Handler main = new Handler(Looper.getMainLooper());
    WindowManager wm;
    Overlay overlay;
    boolean active;
    float x, y;
    Path drag; long downAt; int points;
    boolean gestureBusy;
    final ArrayDeque<GestureDescription> gestures = new ArrayDeque<>();
    boolean shift, ctrl, alt, meta, metaUsed;

    static boolean enabled() { return instance != null; }

    @Override protected void onServiceConnected() {
        instance = this;
        wm = (WindowManager) getSystemService(WINDOW_SERVICE);
        if (Build.VERSION.SDK_INT >= 33) {
            AccessibilityServiceInfo info = getServiceInfo();
            info.flags |= AccessibilityServiceInfo.FLAG_INPUT_METHOD_EDITOR;
            setServiceInfo(info);
        }
        overlay = new Overlay(this);
        WindowManager.LayoutParams p = new WindowManager.LayoutParams(-1, -1, WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                PixelFormat.TRANSLUCENT);
        p.gravity = Gravity.TOP | Gravity.LEFT;
        p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        wm.addView(overlay, p);
        try { Core.start(this); CoreService.start(this); } catch (Exception ignored) {}
        Hub.get().changed();
    }

    @Override public void onDestroy() {
        instance = null;
        if (overlay != null) try { wm.removeView(overlay); } catch (Exception ignored) {}
        Hub.get().changed();
        super.onDestroy();
    }

    @Override public void onAccessibilityEvent(AccessibilityEvent event) {}
    @Override public void onInterrupt() {}

    int width() { Point p = new Point(); wm.getDefaultDisplay().getRealSize(p); return p.x; }
    int height() { Point p = new Point(); wm.getDefaultDisplay().getRealSize(p); return p.y; }

    /** Edge sharing: the PC's pointer entered this tablet. */
    static boolean enter(float nx, float ny) {
        InputService s = instance;
        if (s == null) return false;
        s.main.post(() -> { s.active = true; s.position(nx, ny); s.overlay.flash(); Setup.pcTypingStarted(s); });
        return true;
    }

    static void leave() {
        InputService s = instance;
        if (s == null) return;
        s.main.post(() -> {
            // Read the clipboard while our keyboard is still active, then hand the keyboard back.
            Hub.get().pushClipboardNow(s);
            s.active = false; s.drag = null; s.gestures.clear(); s.shift = s.ctrl = s.alt = s.meta = false; s.overlay.invalidate();
            Setup.pcTypingStopped(s);
        });
    }

    static void inject(JSONObject e, boolean fromViewer) {
        InputService s = instance;
        if (s == null) return;
        s.main.post(() -> s.apply(e, fromViewer));
    }

    void position(float nx, float ny) {
        x = Math.max(0, Math.min(width() - 1, nx * width()));
        y = Math.max(0, Math.min(height() - 1, ny * height()));
        overlay.invalidate();
    }

    void apply(JSONObject e, boolean fromViewer) {
        if (fromViewer) active = true;
        if (!active) return;
        switch (e.optString("e")) {
            case "abs":
                position((float) e.optDouble("x"), (float) e.optDouble("y"));
                if (drag != null && points++ < 2000) drag.lineTo(x, y);
                break;
            case "rel":
                position((x + (float) e.optDouble("dx")) / width(), (y + (float) e.optDouble("dy")) / height());
                if (drag != null && points++ < 2000) drag.lineTo(x, y);
                break;
            case "button": button(e.optString("b"), e.optBoolean("d")); break;
            case "wheel": scroll((float) e.optDouble("dy"), (float) e.optDouble("dx")); break;
            case "key": key(e.optInt("c"), e.optBoolean("d")); break;
            case "text": commit(e.optString("s")); break;
            case "touch": if (e.optInt("id") == 0) touch(e.optString("ph"), (float) e.optDouble("x"), (float) e.optDouble("y")); break;
            case "action": action(e.optString("a")); break;
            case "release_all": drag = null; shift = ctrl = alt = meta = false; break;
            default: break;
        }
    }

    void button(String b, boolean down) {
        switch (b) {
            case "left":
                if (down) { drag = new Path(); drag.moveTo(x, y); downAt = SystemClock.uptimeMillis(); points = 0; }
                else if (drag != null) { Path p = drag; drag = null; gesture(p, Math.max(40, Math.min(4000, SystemClock.uptimeMillis() - downAt))); }
                break;
            case "right": case "back": if (down) performGlobalAction(GLOBAL_ACTION_BACK); break;
            case "middle": if (down) performGlobalAction(GLOBAL_ACTION_HOME); break;
            case "forward": if (down) performGlobalAction(GLOBAL_ACTION_RECENTS); break;
            default: break;
        }
    }

    void touch(String phase, float nx, float ny) {
        position(nx, ny);
        if ("down".equals(phase)) { drag = new Path(); drag.moveTo(x, y); downAt = SystemClock.uptimeMillis(); points = 0; }
        else if ("move".equals(phase)) { if (drag != null && points++ < 2000) drag.lineTo(x, y); }
        else if (drag != null) { Path p = drag; drag = null; gesture(p, Math.max(40, Math.min(4000, SystemClock.uptimeMillis() - downAt))); }
    }

    void action(String a) {
        if ("back".equals(a)) performGlobalAction(GLOBAL_ACTION_BACK);
        else if ("home".equals(a)) performGlobalAction(GLOBAL_ACTION_HOME);
        else if ("recents".equals(a)) performGlobalAction(GLOBAL_ACTION_RECENTS);
    }

    // ---- scrolling: coalesce wheel notches into accessibility scroll actions (Velixa approach)
    int pendingScroll; boolean scrollScheduled;

    void scroll(float dy, float dx) {
        if (dy == 0) return;
        pendingScroll = dy > 0 ? 1 : -1;
        if (scrollScheduled) return;
        scrollScheduled = true;
        main.postDelayed(() -> {
            scrollScheduled = false;
            int dir = pendingScroll; pendingScroll = 0;
            if (!active || dir == 0) return;
            AccessibilityNodeInfo root = getRootInActiveWindow();
            AccessibilityNodeInfo target = findScrollable(root);
            if (target != null) { target.performAction(dir > 0 ? AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD : AccessibilityNodeInfo.ACTION_SCROLL_FORWARD); return; }
            if (gestureBusy || !gestures.isEmpty() || drag != null) return;
            Path p = new Path();
            float sy = Math.max(height() * .3f, Math.min(height() * .7f, y));
            p.moveTo(x, sy); p.lineTo(x, sy + dir * height() * .18f);
            gesture(p, 300);
        }, 80);
    }

    AccessibilityNodeInfo findScrollable(AccessibilityNodeInfo node) {
        if (node == null) return null;
        android.graphics.Rect r = new android.graphics.Rect();
        node.getBoundsInScreen(r);
        if (!node.isVisibleToUser() || !r.contains((int) x, (int) y)) return null;
        for (int i = node.getChildCount() - 1; i >= 0; i--) { AccessibilityNodeInfo f = findScrollable(node.getChild(i)); if (f != null) return f; }
        return node.isScrollable() ? node : null;
    }

    void gesture(Path path, long duration) {
        if (gestures.size() >= 8) return;
        gestures.add(new GestureDescription.Builder().addStroke(new GestureDescription.StrokeDescription(path, 0, duration)).build());
        nextGesture();
    }

    void nextGesture() {
        if (gestureBusy || gestures.isEmpty()) return;
        gestureBusy = true;
        GestureDescription g = gestures.poll();
        boolean ok = dispatchGesture(g, new GestureResultCallback() {
            @Override public void onCompleted(GestureDescription d) { gestureBusy = false; nextGesture(); }
            @Override public void onCancelled(GestureDescription d) { gestureBusy = false; gestures.clear(); }
        }, main);
        if (!ok) { gestureBusy = false; gestures.clear(); }
    }

    // ---- keyboard (evdev codes)
    static final String NORMAL = "\0\0" + "1234567890-=" + "\0\0" + "qwertyuiop[]" + "\0\0" + "asdfghjkl;'`" + "\0\\" + "zxcvbnm,./";
    static final String SHIFTED = "\0\0" + "!@#$%^&*()_+" + "\0\0" + "QWERTYUIOP{}" + "\0\0" + "ASDFGHJKL:\"~" + "\0|" + "ZXCVBNM<>?";

    void key(int c, boolean down) {
        switch (c) {
            case 42: case 54: shift = down; return;
            case 29: case 97: ctrl = down; return;
            case 56: case 100: alt = down; return;
            case 125: case 126:
                if (down) { meta = true; metaUsed = false; } else { meta = false; if (!metaUsed) performGlobalAction(GLOBAL_ACTION_HOME); }
                return;
            default: break;
        }
        if (!down) return;
        metaUsed = true;
        if (c == 1) { performGlobalAction(GLOBAL_ACTION_BACK); return; }
        if (alt && c == 15) { performGlobalAction(GLOBAL_ACTION_RECENTS); return; }
        if (meta && c == 32) { performGlobalAction(GLOBAL_ACTION_HOME); return; } // Meta+D
        int code = special(c);
        if (code == 0 && ctrl) code = letterCode(c);
        if (code != 0) { sendKey(code); return; }
        if (c < NORMAL.length()) {
            char ch = (shift ? SHIFTED : NORMAL).charAt(c);
            if (ch != 0) { commit(String.valueOf(ch)); return; }
        }
        if (c == 57) commit(" ");
    }

    static int special(int c) {
        switch (c) {
            case 14: return KeyEvent.KEYCODE_DEL;
            case 28: case 96: return KeyEvent.KEYCODE_ENTER;
            case 15: return KeyEvent.KEYCODE_TAB;
            case 111: return KeyEvent.KEYCODE_FORWARD_DEL;
            case 102: return KeyEvent.KEYCODE_MOVE_HOME;
            case 107: return KeyEvent.KEYCODE_MOVE_END;
            case 103: return KeyEvent.KEYCODE_DPAD_UP;
            case 108: return KeyEvent.KEYCODE_DPAD_DOWN;
            case 105: return KeyEvent.KEYCODE_DPAD_LEFT;
            case 106: return KeyEvent.KEYCODE_DPAD_RIGHT;
            case 104: return KeyEvent.KEYCODE_PAGE_UP;
            case 109: return KeyEvent.KEYCODE_PAGE_DOWN;
            default: return 0;
        }
    }

    static int letterCode(int c) {
        String row = NORMAL;
        if (c < row.length()) { char ch = row.charAt(c); if (ch >= 'a' && ch <= 'z') return KeyEvent.KEYCODE_A + (ch - 'a'); }
        return 0;
    }

    InputConnection connection() {
        if (Build.VERSION.SDK_INT >= 33 && getInputMethod() != null) {
            android.accessibilityservice.InputMethod.AccessibilityInputConnection a = getInputMethod().getCurrentInputConnection();
            if (a != null) return new A11yConnection(a);
        }
        TrinixKeyboard k = TrinixKeyboard.current;
        return k == null ? null : k.getCurrentInputConnection();
    }

    void commit(String text) {
        InputConnection ic = connection();
        if (ic != null) ic.commitText(text, 1);
        else Hub.get().toast("To type here from the PC, open Trinix Ultra and tap Finish setup");
    }

    void sendKey(int code) {
        InputConnection ic = connection();
        if (ic == null) { if (code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_DEL) commit(""); return; }
        int metaState = (ctrl ? KeyEvent.META_CTRL_ON | KeyEvent.META_CTRL_LEFT_ON : 0) | (shift ? KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON : 0) | (alt ? KeyEvent.META_ALT_ON : 0);
        long now = SystemClock.uptimeMillis();
        for (int a : new int[]{KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP})
            ic.sendKeyEvent(new KeyEvent(now, now, a, code, 0, metaState, android.view.KeyCharacterMap.VIRTUAL_KEYBOARD, 0, KeyEvent.FLAG_SOFT_KEYBOARD | KeyEvent.FLAG_KEEP_TOUCH_MODE));
    }

    /** Adapter so API 33+ accessibility input connections can be used like an IME connection. */
    static final class A11yConnection extends android.view.inputmethod.BaseInputConnection {
        final android.accessibilityservice.InputMethod.AccessibilityInputConnection a;
        A11yConnection(android.accessibilityservice.InputMethod.AccessibilityInputConnection a) { super(new View(instance), false); this.a = a; }
        @Override public boolean commitText(CharSequence text, int pos) { a.commitText(text, pos, null); return true; }
        @Override public boolean sendKeyEvent(KeyEvent e) { a.sendKeyEvent(e); return true; }
    }

    final class Overlay extends View {
        final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        long flashUntil;
        Overlay(Context c) { super(c); setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO); }
        void flash() { flashUntil = SystemClock.uptimeMillis() + 600; invalidate(); }
        @Override protected void onDraw(Canvas canvas) {
            if (!active) return;
            float d = getResources().getDisplayMetrics().density;
            long left = flashUntil - SystemClock.uptimeMillis();
            if (left > 0) {
                paint.setStyle(Paint.Style.FILL);
                paint.setColor(Color.argb((int) Math.min(140, left * 140 / 400), 230, 230, 230));
                canvas.drawCircle(x, y, 26 * d, paint);
                postInvalidateDelayed(16);
            }
            Path p = new Path();
            p.moveTo(x, y); p.lineTo(x + 4 * d, y + 21 * d); p.lineTo(x + 9 * d, y + 15 * d); p.lineTo(x + 17 * d, y + 14 * d); p.close();
            paint.setStyle(Paint.Style.FILL); paint.setColor(Color.WHITE); canvas.drawPath(p, paint);
            paint.setStyle(Paint.Style.STROKE); paint.setStrokeWidth(1.5f * d); paint.setColor(Color.rgb(20, 20, 20)); canvas.drawPath(p, paint);
        }
    }
}
