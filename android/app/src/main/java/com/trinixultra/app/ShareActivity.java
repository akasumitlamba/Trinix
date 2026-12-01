package com.trinixultra.app;

import android.app.Activity;
import android.content.Intent;
import android.media.projection.MediaProjectionManager;
import android.os.Bundle;

/** Invisible activity that shows Android's screen-capture consent prompt. */
public final class ShareActivity extends Activity {
    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (b == null) startActivityForResult(getSystemService(MediaProjectionManager.class).createScreenCaptureIntent(), 1);
    }
    @Override protected void onActivityResult(int req, int code, Intent data) {
        ShareService.consentResult(this, code, data);
        finish();
    }
}
