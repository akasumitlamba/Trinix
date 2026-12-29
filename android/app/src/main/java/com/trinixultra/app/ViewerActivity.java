package com.trinixultra.app;

import android.app.Activity;
import android.content.Context;
import android.graphics.Color;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.nio.ByteBuffer;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;

/**
 * Shows another device's screen: Remote view, Second screen (extended PC
 * desktop) or Mirror. Touch controls the other device: tap = click,
 * drag = drag, hold = right click, two fingers = scroll.
 */
public final class ViewerActivity extends Activity implements SurfaceHolder.Callback {
    private static volatile ViewerActivity current;

    String peer;
    boolean extend, byRole, control;
    volatile int vw = 1920, vh = 1080;
    android.app.AlertDialog confirm;
    SurfaceView surface;
    FrameLayout root;
    TextView status;
    LinearLayout bar;
    EditText typing;
    final ArrayBlockingQueue<byte[]> queue = new ArrayBlockingQueue<>(30);
    volatile boolean running;
    Thread decoder;
    volatile android.view.Surface target;
    boolean audioRequested;

    // ---------------------------------------------------------------- static hooks (from Hub)

    static void feed(String peer, byte[] ev, int off) {
        ViewerActivity a = current;
        if (a == null || !peer.equals(a.peer) || ev.length - off < 13) return;
        boolean key = (ev[off + 12] & 1) == 1;
        byte[] au = new byte[ev.length - off - 13];
        System.arraycopy(ev, off + 13, au, 0, au.length);
        if (!a.queue.offer(key ? mark(au) : au)) {
            a.queue.clear();
            Proto.ctrl(peer, Proto.o("t", "keyframe"));
        }
    }

    /** Keyframes are tagged by a leading 0xFF so the decoder thread can find them. */
    static byte[] mark(byte[] au) { byte[] b = new byte[au.length + 1]; b[0] = (byte) 0xFF; System.arraycopy(au, 0, b, 1, au.length); return b; }

    static void started(String peer, int w, int h, boolean control) {
        ViewerActivity a = current;
        if (a == null || !peer.equals(a.peer)) return;
        // Set at once: the decoder needs the size for the keyframe that follows.
        a.vw = Math.max(16, w); a.vh = Math.max(16, h);
        a.runOnUiThread(() -> {
            a.control = control;
            a.layoutSurface();
            a.setStatus(control ? "" : "View only");
        });
    }

    static void status(String peer, String s) {
        ViewerActivity a = current;
        if (a != null && peer.equals(a.peer)) a.runOnUiThread(() -> a.setStatus(s));
    }

    static void close(String peer) {
        ViewerActivity a = current;
        if (a != null && peer.equals(a.peer)) a.runOnUiThread(() -> { a.byRole = false; a.finish(); });
    }

    /** The PC's own screens just went off: keep that, or they come back by themselves. secs 0 = settled. */
    static void confirmDisplay(String peer, int secs) {
        ViewerActivity a = current;
        if (a == null || !peer.equals(a.peer)) return;
        a.runOnUiThread(() -> {
            if (a.confirm != null) { a.confirm.dismiss(); a.confirm = null; }
            if (secs <= 0 || a.isFinishing()) return;
            a.confirm = new android.app.AlertDialog.Builder(a)
                    .setTitle("Keep this display setup?")
                    .setMessage(Hub.get().name(peer) + "'s own screen is off. It comes back on in " + secs + " seconds unless you keep this.")
                    .setPositiveButton("Keep", (d, w) -> Proto.ctrl(peer, Proto.o("t", "display_keep", "keep", true)))
                    .setNegativeButton("Turn it back on", (d, w) -> Proto.ctrl(peer, Proto.o("t", "display_keep", "keep", false)))
                    .setCancelable(false).show();
        });
    }

    static boolean viewing(String peer) { ViewerActivity a = current; return a != null && peer.equals(a.peer); }

    // ---------------------------------------------------------------- lifecycle

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Core.start(this);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);
        surface = new SurfaceView(this);
        surface.getHolder().addCallback(this);
        root.addView(surface, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));
        status = new TextView(this);
        status.setTextColor(Color.rgb(200, 200, 200));
        status.setTextSize(16);
        status.setGravity(Gravity.CENTER);
        root.addView(status, new FrameLayout.LayoutParams(-1, -2, Gravity.CENTER));
        // Controls live in a small pull-tab on the left edge (drag it up/down), so the
        // whole screen stays touchable, including window buttons in the corners.
        bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.VERTICAL);
        bar.setGravity(Gravity.CENTER_HORIZONTAL);
        android.graphics.drawable.GradientDrawable bg = new android.graphics.drawable.GradientDrawable();
        bg.setColor(0xCC1A1A1A); bg.setCornerRadii(new float[]{0, 0, Ui.dp(this, 14), Ui.dp(this, 14), Ui.dp(this, 14), Ui.dp(this, 14), 0, 0});
        bar.setBackground(bg);
        android.widget.ImageButton handle = small(R.drawable.ic_more);
        LinearLayout tools = new LinearLayout(this);
        tools.setOrientation(LinearLayout.VERTICAL);
        tools.setVisibility(View.GONE);
        android.widget.ImageButton kb = small(R.drawable.ic_keyboard);
        kb.setOnClickListener(v -> showKeyboard());
        android.widget.ImageButton back = small(R.drawable.ic_back_nav);
        back.setOnClickListener(v -> tapKey(1));
        android.widget.ImageButton close = small(R.drawable.ic_close);
        close.setOnClickListener(v -> { if (byRole) Hub.get().setRole(Core.id, "own", ""); byRole = false; finish(); });
        tools.addView(kb); tools.addView(back); tools.addView(close);
        bar.addView(handle); bar.addView(tools);
        bar.setAlpha(0.55f);
        final float[] drag = new float[3];
        handle.setOnTouchListener((v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN: drag[0] = e.getRawY(); drag[1] = bar.getTranslationY(); drag[2] = 0; return true;
                case MotionEvent.ACTION_MOVE:
                    float d = e.getRawY() - drag[0];
                    if (Math.abs(d) > Ui.dp(this, 6)) drag[2] = 1;
                    float lim = root.getHeight() / 2f - Ui.dp(this, 40);
                    bar.setTranslationY(Math.max(-lim, Math.min(lim, drag[1] + d)));
                    return true;
                case MotionEvent.ACTION_UP:
                    if (drag[2] == 0) { boolean open = tools.getVisibility() != View.VISIBLE; tools.setVisibility(open ? View.VISIBLE : View.GONE); bar.setAlpha(open ? 0.95f : 0.55f); }
                    return true;
                default: return true;
            }
        });
        root.addView(bar, new FrameLayout.LayoutParams(-2, -2, Gravity.START | Gravity.CENTER_VERTICAL));
        typing = new EditText(this);
        typing.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD);
        typing.setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_ACTION_NONE);
        typing.setAlpha(0.01f);
        typing.addTextChangedListener(new TextWatcher() {
            String before = "";
            public void beforeTextChanged(CharSequence s, int a, int c, int d) { before = s.toString(); }
            public void onTextChanged(CharSequence s, int a, int c, int d) {}
            public void afterTextChanged(Editable e) {
                String now = e.toString();
                if (now.length() > before.length() && now.startsWith(before)) Proto.input(peer, Proto.o("e", "text", "s", now.substring(before.length())));
                else if (now.length() < before.length()) for (int i = 0; i < before.length() - now.length(); i++) tapKey(14);
                if (now.length() > 200) { typing.removeTextChangedListener(this); e.clear(); typing.addTextChangedListener(this); }
            }
        });
        typing.setOnKeyListener((v, code, ev) -> {
            if (ev.getAction() != KeyEvent.ACTION_DOWN) return false;
            if (code == KeyEvent.KEYCODE_DEL && typing.getText().length() == 0) { tapKey(14); return true; }
            if (code == KeyEvent.KEYCODE_ENTER) { tapKey(28); return true; }
            return false;
        });
        root.addView(typing, new FrameLayout.LayoutParams(1, 1, Gravity.BOTTOM));
        setContentView(root);
        surface.setOnTouchListener(this::onTouch);
        open(getIntent());
    }

    @Override protected void onNewIntent(android.content.Intent i) {
        super.onNewIntent(i);
        if (!i.getStringExtra("peer").equals(peer)) { stopViewing(); open(i); }
        else if (i.getBooleanExtra("extend", false) != extend) open(i); // same PC, other display mode: no view_stop in between
    }

    private void open(android.content.Intent i) {
        peer = i.getStringExtra("peer");
        extend = i.getBooleanExtra("extend", false);
        byRole = i.getBooleanExtra("byRole", false);
        current = this;
        queue.clear();
        setStatus("Asking " + Hub.get().name(peer) + " to share…");
        Proto.ctrl(peer, Proto.o("t", "view_request", "control", true, "extend", extend));
        // Remote view brings the device's sound along; a second screen/mirror of a PC keeps sound on the PC.
        if (!byRole && Hub.get().caps(peer).optJSONArray("audio_out") != null && Hub.get().caps(peer).optJSONArray("audio_out").toString().contains("system")) {
            Hub.get().requestAudio(peer, "system", true);
            audioRequested = true;
        }
    }

    private void stopViewing() {
        if (peer == null) return;
        Proto.ctrl(peer, Proto.o("t", "view_stop", "reason", ""));
        if (audioRequested) Hub.get().requestAudio(peer, "system", false);
        audioRequested = false;
        if (current == this) current = null;
        if (byRole && peer.equals(Hub.get().roleViewer)) Hub.get().roleViewer = null;
    }

    @Override protected void onResume() {
        super.onResume();
        immersive();
    }

    @Override protected void onDestroy() {
        stopViewing();
        running = false;
        if (confirm != null) confirm.dismiss();
        if (decoder != null) decoder.interrupt();
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    void immersive() {
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
    }

    android.widget.ImageButton small(int icon) {
        android.widget.ImageButton b = new android.widget.ImageButton(this);
        b.setImageResource(icon);
        b.setImageTintList(android.content.res.ColorStateList.valueOf(Color.WHITE));
        b.setBackgroundColor(Color.TRANSPARENT);
        int p = Ui.dp(this, 12);
        b.setPadding(p, p, p, p);
        return b;
    }

    void setStatus(String s) { status.setText(s); status.setVisibility(s.isEmpty() ? View.GONE : View.VISIBLE); }

    void showKeyboard() {
        typing.requestFocus();
        ((InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE)).showSoftInput(typing, InputMethodManager.SHOW_IMPLICIT);
    }

    void tapKey(int c) {
        Proto.input(peer, Proto.o("e", "key", "c", c, "d", true));
        Proto.input(peer, Proto.o("e", "key", "c", c, "d", false));
    }

    void layoutSurface() {
        int W = root.getWidth(), H = root.getHeight();
        if (W == 0 || H == 0) { root.post(this::layoutSurface); return; }
        float s = Math.min((float) W / vw, (float) H / vh);
        ViewGroup.LayoutParams p = surface.getLayoutParams();
        p.width = Math.round(vw * s); p.height = Math.round(vh * s);
        surface.setLayoutParams(p);
    }

    @Override public void onConfigurationChanged(android.content.res.Configuration c) { super.onConfigurationChanged(c); root.post(this::layoutSurface); }

    // ---------------------------------------------------------------- decoding

    @Override public void surfaceCreated(SurfaceHolder h) {
        target = h.getSurface();
        running = true;
        decoder = new Thread(this::decodeLoop, "txu-decode");
        decoder.start();
        Proto.ctrl(peer, Proto.o("t", "keyframe"));
    }
    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int hh) {}
    @Override public void surfaceDestroyed(SurfaceHolder h) { running = false; if (decoder != null) decoder.interrupt(); }

    private void decodeLoop() {
        MediaCodec codec = null;
        try {
            byte[] first;
            while (true) { // wait for a keyframe with SPS/PPS
                first = queue.poll(500, TimeUnit.MILLISECONDS);
                if (!running) return;
                if (first != null && first[0] == (byte) 0xFF) break;
                if (first == null) Proto.ctrl(peer, Proto.o("t", "keyframe"));
            }
            byte[] au = java.util.Arrays.copyOfRange(first, 1, first.length);
            byte[][] ps = paramSets(au);
            MediaFormat f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, vw, vh);
            if (ps[0] != null) f.setByteBuffer("csd-0", ByteBuffer.wrap(ps[0]));
            if (ps[1] != null) f.setByteBuffer("csd-1", ByteBuffer.wrap(ps[1]));
            f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
            codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC);
            codec.configure(f, target, null, 0);
            codec.start();
            byte[] sps = ps[0];
            runOnUiThread(() -> setStatus(control ? "" : "View only"));
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            byte[] next = au;
            long frames = 0;
            while (running) {
                if (next != null) {
                    int in = codec.dequeueInputBuffer(20_000);
                    if (in >= 0) {
                        ByteBuffer buf = codec.getInputBuffer(in);
                        buf.clear(); buf.put(next);
                        codec.queueInputBuffer(in, 0, next.length, SystemClock.uptimeMillis() * 1000, 0);
                        next = null;
                    }
                }
                int out = codec.dequeueOutputBuffer(info, 0);
                while (out >= 0) {
                    // Render only the newest frame to keep latency low.
                    codec.releaseOutputBuffer(out, true);
                    if (frames == 0) android.util.Log.i("TrinixUltra", "viewer: first frame from " + peer.substring(0, 8) + " " + vw + "x" + vh);
                    frames++;
                    out = codec.dequeueOutputBuffer(info, 0);
                }
                if (next == null) {
                    byte[] b = queue.poll(15, TimeUnit.MILLISECONDS);
                    if (b != null) next = b[0] == (byte) 0xFF ? java.util.Arrays.copyOfRange(b, 1, b.length) : b;
                    if (b != null && b[0] == (byte) 0xFF) {
                        byte[][] n = paramSets(next);
                        if (n[0] != null && !java.util.Arrays.equals(n[0], sps)) {
                            // Another display mode has another resolution: set the decoder up again.
                            sps = n[0];
                            MediaFormat nf = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, vw, vh);
                            nf.setByteBuffer("csd-0", ByteBuffer.wrap(n[0]));
                            if (n[1] != null) nf.setByteBuffer("csd-1", ByteBuffer.wrap(n[1]));
                            nf.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
                            codec.stop();
                            codec.configure(nf, target, null, 0);
                            codec.start();
                            runOnUiThread(() -> setStatus(control ? "" : "View only"));
                        }
                    }
                }
            }
        } catch (InterruptedException ignored) {
        } catch (Exception e) {
            android.util.Log.w("TrinixUltra", "decoder", e);
            runOnUiThread(() -> setStatus("Video error: " + e.getMessage()));
        } finally {
            if (codec != null) { try { codec.stop(); } catch (Exception ignored) {} codec.release(); }
        }
    }

    /** Extract SPS (type 7) and PPS (type 8) NAL units with start codes. */
    static byte[][] paramSets(byte[] b) {
        byte[][] r = new byte[2][];
        int i = 0, n = b.length;
        java.util.List<int[]> nals = new java.util.ArrayList<>();
        while (i + 3 < n) {
            if (b[i] == 0 && b[i + 1] == 0 && (b[i + 2] == 1 || (b[i + 2] == 0 && i + 3 < n && b[i + 3] == 1))) {
                int sc = b[i + 2] == 1 ? 3 : 4;
                nals.add(new int[]{i, i + sc});
                i += sc;
            } else i++;
        }
        for (int k = 0; k < nals.size(); k++) {
            int start = nals.get(k)[0], payload = nals.get(k)[1];
            int end = k + 1 < nals.size() ? nals.get(k + 1)[0] : n;
            if (payload >= n) continue;
            int type = b[payload] & 0x1f;
            if (type == 7 && r[0] == null) r[0] = java.util.Arrays.copyOfRange(b, start, end);
            if (type == 8 && r[1] == null) r[1] = java.util.Arrays.copyOfRange(b, start, end);
        }
        return r;
    }

    // ---------------------------------------------------------------- touch → input

    /** Real multi-touch: every finger is forwarded; the other device interprets taps, holds, scrolls and pinches. */
    final android.util.SparseArray<float[]> last = new android.util.SparseArray<>();

    void sendTouch(int id, String phase, float nx, float ny) {
        Proto.input(peer, Proto.o("e", "touch", "id", id, "ph", phase, "x", nx, "y", ny));
    }

    boolean onTouch(View v, MotionEvent e) {
        if (!control) return true;
        int w = Math.max(1, v.getWidth()), h = Math.max(1, v.getHeight());
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN: {
                int i = e.getActionIndex(), id = e.getPointerId(i);
                float nx = clamp(e.getX(i) / w), ny = clamp(e.getY(i) / h);
                last.put(id, new float[]{nx, ny});
                sendTouch(id, "down", nx, ny);
                break;
            }
            case MotionEvent.ACTION_MOVE:
                for (int i = 0; i < e.getPointerCount(); i++) {
                    int id = e.getPointerId(i);
                    float nx = clamp(e.getX(i) / w), ny = clamp(e.getY(i) / h);
                    float[] p = last.get(id);
                    if (p == null || Math.abs(p[0] - nx) * w >= 1 || Math.abs(p[1] - ny) * h >= 1) {
                        last.put(id, new float[]{nx, ny});
                        sendTouch(id, "move", nx, ny);
                    }
                }
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP: {
                int i = e.getActionIndex(), id = e.getPointerId(i);
                sendTouch(id, "up", clamp(e.getX(i) / w), clamp(e.getY(i) / h));
                last.remove(id);
                break;
            }
            case MotionEvent.ACTION_CANCEL:
                for (int i = 0; i < last.size(); i++) { float[] p = last.valueAt(i); sendTouch(last.keyAt(i), "cancel", p[0], p[1]); }
                last.clear();
                break;
            default: break;
        }
        return true;
    }

    static float clamp(float v) { return Math.max(0, Math.min(1, v)); }

    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        // Hardware keyboard attached to the tablet types on the other device.
        if (e.getDevice() != null && !e.getDevice().isVirtual() && e.getKeyCode() != KeyEvent.KEYCODE_BACK) {
            int c = evdev(e.getKeyCode());
            if (c > 0 && (e.getAction() == KeyEvent.ACTION_DOWN || e.getAction() == KeyEvent.ACTION_UP)) {
                Proto.input(peer, Proto.o("e", "key", "c", c, "d", e.getAction() == KeyEvent.ACTION_DOWN));
                return true;
            }
        }
        return super.dispatchKeyEvent(e);
    }

    static int evdev(int k) {
        if (k >= KeyEvent.KEYCODE_A && k <= KeyEvent.KEYCODE_Z) {
            String order = "qwertyuiop..asdfghjkl.....zxcvbnm";
            char ch = (char) ('a' + (k - KeyEvent.KEYCODE_A));
            int idx = order.indexOf(ch);
            if (idx < 10) return 16 + idx;
            if (idx >= 12 && idx < 21) return 30 + (idx - 12);
            return 44 + (idx - 26);
        }
        if (k >= KeyEvent.KEYCODE_1 && k <= KeyEvent.KEYCODE_9) return 2 + (k - KeyEvent.KEYCODE_1);
        switch (k) {
            case KeyEvent.KEYCODE_0: return 11;
            case KeyEvent.KEYCODE_ENTER: return 28;
            case KeyEvent.KEYCODE_DEL: return 14;
            case KeyEvent.KEYCODE_FORWARD_DEL: return 111;
            case KeyEvent.KEYCODE_SPACE: return 57;
            case KeyEvent.KEYCODE_TAB: return 15;
            case KeyEvent.KEYCODE_ESCAPE: return 1;
            case KeyEvent.KEYCODE_SHIFT_LEFT: return 42;
            case KeyEvent.KEYCODE_SHIFT_RIGHT: return 54;
            case KeyEvent.KEYCODE_CTRL_LEFT: return 29;
            case KeyEvent.KEYCODE_CTRL_RIGHT: return 97;
            case KeyEvent.KEYCODE_ALT_LEFT: return 56;
            case KeyEvent.KEYCODE_ALT_RIGHT: return 100;
            case KeyEvent.KEYCODE_META_LEFT: return 125;
            case KeyEvent.KEYCODE_DPAD_UP: return 103;
            case KeyEvent.KEYCODE_DPAD_DOWN: return 108;
            case KeyEvent.KEYCODE_DPAD_LEFT: return 105;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return 106;
            case KeyEvent.KEYCODE_MINUS: return 12;
            case KeyEvent.KEYCODE_EQUALS: return 13;
            case KeyEvent.KEYCODE_LEFT_BRACKET: return 26;
            case KeyEvent.KEYCODE_RIGHT_BRACKET: return 27;
            case KeyEvent.KEYCODE_SEMICOLON: return 39;
            case KeyEvent.KEYCODE_APOSTROPHE: return 40;
            case KeyEvent.KEYCODE_GRAVE: return 41;
            case KeyEvent.KEYCODE_BACKSLASH: return 43;
            case KeyEvent.KEYCODE_COMMA: return 51;
            case KeyEvent.KEYCODE_PERIOD: return 52;
            case KeyEvent.KEYCODE_SLASH: return 53;
            default: return 0;
        }
    }
}
