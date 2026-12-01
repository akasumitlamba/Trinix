package com.trinixultra.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.LinearLayout;
import android.widget.Toast;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** "Share → Trinix Ultra" from any app: pick a device and send. */
public final class SendActivity extends Activity {
    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        Core.start(this);
        CoreService.start(this);
        List<Uri> uris = new ArrayList<>();
        Intent i = getIntent();
        if (Intent.ACTION_SEND.equals(i.getAction())) { Uri u = i.getParcelableExtra(Intent.EXTRA_STREAM); if (u != null) uris.add(u); }
        else if (Intent.ACTION_SEND_MULTIPLE.equals(i.getAction())) { ArrayList<Uri> l = i.getParcelableArrayListExtra(Intent.EXTRA_STREAM); if (l != null) uris.addAll(l); }
        String text = i.getStringExtra(Intent.EXTRA_TEXT);
        LinearLayout col = Ui.column(this);
        int pad = Ui.dp(this, 18);
        col.setPadding(pad, pad, pad, pad);
        col.addView(Ui.title(this, "Send to…"));
        JSONArray peers = Hub.get().peers;
        boolean any = false;
        for (int k = 0; k < peers.length(); k++) {
            JSONObject p = peers.optJSONObject(k);
            if (!p.optBoolean("online")) continue;
            any = true;
            String id = p.optString("id");
            col.addView(Ui.button(this, Ui.deviceIcon(p.optString("kind")), p.optString("name"), false, v -> {
                if (!uris.isEmpty()) Files.send(id, uris);
                else if (text != null) Proto.ctrl(id, Proto.o("t", "clip_text", "text", text));
                Toast.makeText(this, uris.isEmpty() ? "Text sent to its clipboard" : "Sending…", Toast.LENGTH_SHORT).show();
                finish();
            }), Ui.wrap(this, 8));
        }
        if (!any) col.addView(Ui.text(this, "No paired device is online. Open Trinix Ultra on your PC.", 14, Ui.MUTED));
        setContentView(col);
    }
}
