package com.trinixultra.app;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.widget.LinearLayout;

/** Arrange screens: drag cards to match your table; tap one to open it. */
public final class ArrangeActivity extends Activity {
    DeskView desk;
    final Runnable refresh = () -> desk.invalidate();

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Core.start(this);
        LinearLayout col = Ui.column(this);
        int pad = Ui.dp(this, 18);
        col.setPadding(pad, pad, pad, pad);
        col.addView(Ui.title(this, "Arrange screens"));
        col.addView(Ui.text(this, "Drag the screens so they match where the devices sit on your table. Your PC's mouse crosses where two screens touch.", 13, Ui.MUTED));
        desk = new DeskView(this);
        desk.onPick = id -> { if (!id.equals(Core.id)) startActivity(new Intent(this, DeviceActivity.class).putExtra("peer", id)); };
        col.addView(desk, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(col);
    }
    @Override protected void onResume() { super.onResume(); Hub.get().listeners.add(refresh); }
    @Override protected void onPause() { Hub.get().listeners.remove(refresh); super.onPause(); }
}
