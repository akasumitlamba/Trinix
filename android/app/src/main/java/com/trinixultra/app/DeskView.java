package com.trinixultra.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import org.json.JSONArray;
import org.json.JSONObject;

/** The shared desk on the tablet: drag screens to match the table, tap to open a device. */
final class DeskView extends View {
    interface OnPick { void pick(String id); }

    final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    OnPick onPick;
    float scale = 1, ox, oy;
    String dragId; float dragDx, dragDy, dragX, dragY, downX, downY; boolean moved;

    DeskView(Context c) { super(c); }

    JSONArray cards() { JSONArray a = Hub.get().desk.optJSONArray("cards"); return a == null ? new JSONArray() : a; }

    void fit() {
        JSONArray cards = cards();
        float x0 = Float.MAX_VALUE, y0 = Float.MAX_VALUE, x1 = -Float.MAX_VALUE, y1 = -Float.MAX_VALUE;
        for (int i = 0; i < cards.length(); i++) {
            JSONObject c = cards.optJSONObject(i);
            float x = (float) c.optDouble("x"), y = (float) c.optDouble("y");
            x0 = Math.min(x0, x); y0 = Math.min(y0, y);
            x1 = Math.max(x1, x + (float) c.optDouble("w")); y1 = Math.max(y1, y + (float) c.optDouble("h"));
        }
        if (cards.length() == 0) return;
        float pad = Ui.dp(getContext(), 24);
        scale = Math.min((getWidth() - 2 * pad) / (x1 - x0), (getHeight() - 2 * pad) / (y1 - y0));
        ox = getWidth() / 2f - (x0 + x1) / 2f * scale;
        oy = getHeight() / 2f - (y0 + y1) / 2f * scale;
    }

    @Override protected void onDraw(Canvas canvas) {
        if (dragId == null) fit();
        JSONArray cards = cards();
        float d = getResources().getDisplayMetrics().density;
        for (int i = 0; i < cards.length(); i++) {
            JSONObject c = cards.optJSONObject(i);
            String id = c.optString("id");
            boolean me = id.equals(Core.id);
            boolean online = me || Hub.get().online(id);
            float x = ox + (float) c.optDouble("x") * scale, y = oy + (float) c.optDouble("y") * scale;
            if (id.equals(dragId)) { x = dragX; y = dragY; }
            RectF r = new RectF(x, y, x + (float) c.optDouble("w") * scale, y + (float) c.optDouble("h") * scale);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(me ? Ui.LOCAL : online ? Ui.CARD : Ui.CARD_OFF);
            canvas.drawRoundRect(r, 8 * d, 8 * d, paint);
            paint.setStyle(Paint.Style.STROKE); paint.setStrokeWidth(d); paint.setColor(0x40FFFFFF);
            canvas.drawRoundRect(r, 8 * d, 8 * d, paint);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(Color.WHITE);
            paint.setTextSize(13 * d); paint.setTextAlign(Paint.Align.CENTER);
            String name = me ? "This tablet" : Hub.get().name(id);
            canvas.drawText(name, r.centerX(), r.centerY(), paint);
            paint.setTextSize(10.5f * d);
            String role = c.optString("role", "own");
            String sub = "own".equals(role) ? (me ? "" : online ? "Side by side" : "Offline")
                    : ("second_screen".equals(role) ? "Second screen of " : "Mirrors ") + (c.optString("host").equals(Core.id) ? "this tablet" : Hub.get().name(c.optString("host")));
            canvas.drawText(sub, r.centerX(), r.centerY() + 16 * d, paint);
        }
    }

    @Override public boolean onTouchEvent(MotionEvent e) {
        float x = e.getX(), y = e.getY();
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN: {
                dragId = null; moved = false; downX = x; downY = y;
                JSONArray cards = cards();
                for (int i = cards.length() - 1; i >= 0; i--) {
                    JSONObject c = cards.optJSONObject(i);
                    float cx = ox + (float) c.optDouble("x") * scale, cy = oy + (float) c.optDouble("y") * scale;
                    if (x >= cx && y >= cy && x <= cx + c.optDouble("w") * scale && y <= cy + c.optDouble("h") * scale) {
                        dragId = c.optString("id"); dragDx = x - cx; dragDy = y - cy; dragX = cx; dragY = cy;
                        break;
                    }
                }
                return true;
            }
            case MotionEvent.ACTION_MOVE:
                if (dragId != null && (moved || Math.hypot(x - downX, y - downY) > Ui.dp(getContext(), 8))) {
                    moved = true; dragX = x - dragDx; dragY = y - dragDy; invalidate();
                }
                return true;
            case MotionEvent.ACTION_UP:
                if (dragId != null) {
                    String id = dragId;
                    if (moved) {
                        JSONObject c = Hub.get().card(id);
                        if (c != null) {
                            try {
                                JSONObject n = new JSONObject(c.toString());
                                n.put("x", (dragX - ox) / scale); n.put("y", (dragY - oy) / scale);
                                Hub.get().desk.optJSONArray("cards"); // local copy updates on the desk event
                                Core.nativeSetCard(n.toString());
                                Core.nativeSnap(id);
                            } catch (Exception ignored) {}
                        }
                    } else if (onPick != null) onPick.pick(id);
                }
                dragId = null; invalidate();
                return true;
            default: return true;
        }
    }
}
