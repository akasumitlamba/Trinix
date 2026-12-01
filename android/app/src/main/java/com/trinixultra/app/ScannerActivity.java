package com.trinixultra.app;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.hardware.Camera;
import android.os.Bundle;
import android.view.Gravity;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.TextView;
import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.MultiFormatReader;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.common.HybridBinarizer;
import java.util.Collections;
import java.util.EnumMap;
import java.util.Map;

/** QR scanner for pairing codes (ported from Velixa, uses ZXing core). */
@SuppressWarnings("deprecation")
public final class ScannerActivity extends Activity implements SurfaceHolder.Callback, Camera.PreviewCallback {
    Camera camera; SurfaceView preview; boolean decoding, done; TextView hint;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);
        preview = new SurfaceView(this);
        root.addView(preview, new FrameLayout.LayoutParams(-1, -1));
        hint = new TextView(this);
        hint.setText("Scan the QR code shown by Trinix Ultra on your PC\nAdd device, then Show pairing code");
        hint.setTextSize(18); hint.setTextColor(Color.WHITE); hint.setGravity(Gravity.CENTER);
        hint.setPadding(24, 36, 24, 36); hint.setBackgroundColor(0xCC141414);
        root.addView(hint, new FrameLayout.LayoutParams(-1, -2, Gravity.TOP));
        Button cancel = new Button(this);
        cancel.setText("Cancel");
        cancel.setOnClickListener(v -> finish());
        root.addView(cancel, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
        setContentView(root);
        preview.getHolder().addCallback(this);
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) requestPermissions(new String[]{Manifest.permission.CAMERA}, 1);
    }

    @Override public void onRequestPermissionsResult(int r, String[] p, int[] g) {
        super.onRequestPermissionsResult(r, p, g);
        if (g.length > 0 && g[0] == PackageManager.PERMISSION_GRANTED) open(); else hint.setText("Camera access is needed to scan the PC's QR code.\nYou can type the code instead.");
    }

    void open() {
        if (camera != null || done || checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED || !preview.getHolder().getSurface().isValid()) return;
        try {
            int index = 0;
            Camera.CameraInfo info = new Camera.CameraInfo();
            for (int i = 0; i < Camera.getNumberOfCameras(); i++) { Camera.getCameraInfo(i, info); if (info.facing == Camera.CameraInfo.CAMERA_FACING_BACK) { index = i; break; } }
            Camera.getCameraInfo(index, info);
            camera = Camera.open(index);
            Camera.Parameters params = camera.getParameters();
            Camera.Size chosen = params.getPreviewSize();
            for (Camera.Size s : params.getSupportedPreviewSizes()) if (s.width <= 1280 && s.width >= 640 && (chosen.width > 1280 || s.width > chosen.width)) chosen = s;
            params.setPreviewSize(chosen.width, chosen.height);
            if (params.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE)) params.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
            camera.setParameters(params);
            int rotation = getWindowManager().getDefaultDisplay().getRotation() * 90;
            camera.setDisplayOrientation((info.orientation - rotation + 360) % 360);
            camera.setPreviewDisplay(preview.getHolder());
            camera.setPreviewCallback(this);
            camera.startPreview();
        } catch (Exception e) { close(); hint.setText("Could not open the camera. Close other camera apps and try again."); }
    }

    void close() { if (camera != null) { camera.setPreviewCallback(null); camera.stopPreview(); camera.release(); camera = null; } }

    @Override public void onPreviewFrame(byte[] data, Camera source) {
        if (decoding || done) return;
        decoding = true;
        Camera.Size size = source.getParameters().getPreviewSize();
        byte[] copy = data.clone();
        new Thread(() -> {
            String result = null;
            try {
                PlanarYUVLuminanceSource image = new PlanarYUVLuminanceSource(copy, size.width, size.height, 0, 0, size.width, size.height, false);
                Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);
                hints.put(DecodeHintType.POSSIBLE_FORMATS, Collections.singletonList(BarcodeFormat.QR_CODE));
                hints.put(DecodeHintType.TRY_HARDER, true);
                result = new MultiFormatReader().decode(new BinaryBitmap(new HybridBinarizer(image)), hints).getText();
            } catch (Exception ignored) {}
            final String value = result;
            runOnUiThread(() -> {
                decoding = false;
                if (isFinishing() || done || value == null) return;
                if (value.startsWith("txu://pair") && value.length() < 1024) { done = true; setResult(RESULT_OK, new Intent().putExtra("qr", value)); finish(); }
                else hint.setText("That isn't a Trinix Ultra pairing code.\nOpen Add device on your PC.");
            });
        }).start();
    }

    @Override public void surfaceCreated(SurfaceHolder h) { open(); }
    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int hh) {}
    @Override public void surfaceDestroyed(SurfaceHolder h) { close(); }
    @Override protected void onPause() { close(); super.onPause(); }
    @Override protected void onResume() { super.onResume(); open(); }
}
