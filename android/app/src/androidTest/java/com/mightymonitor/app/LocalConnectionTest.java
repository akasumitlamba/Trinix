package com.mightymonitor.app;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.view.View;
import android.widget.EditText;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.rule.ActivityTestRule;
import androidx.test.uiautomator.UiDevice;
import org.junit.Rule;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class LocalConnectionTest {
    @Rule public ActivityTestRule<MainActivity> activity = new ActivityTestRule<>(MainActivity.class);
    @Test public void idlePreviewHasNoBlackCornersAndScannerOpens() throws Exception {
        MainActivity app = activity.getActivity();
        InstrumentationRegistry.getInstrumentation().waitForIdleSync();
        InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> {
            View video = app.findViewById(MainActivity.VIDEO_ID);
            ((View)video.getParent()).requestRectangleOnScreen(new android.graphics.Rect(0, 0, video.getWidth(), video.getHeight()), true);
        });
        Thread.sleep(1000);
        View viewport = (View) app.findViewById(MainActivity.VIDEO_ID).getParent();
        int[] origin = new int[2]; viewport.getLocationOnScreen(origin);
        Bitmap screenshot = InstrumentationRegistry.getInstrumentation().getUiAutomation().takeScreenshot();
        assertNotNull(screenshot);
        assertTrue("Preview has no room", viewport.getHeight() > 24);
        for (int x : new int[]{origin[0] + 2, origin[0] + viewport.getWidth() - 3}) {
            for (int y : new int[]{origin[1] + 2, origin[1] + viewport.getHeight() - 3}) {
                int pixel = screenshot.getPixel(x, y);
                assertTrue("Black idle preview corner", Color.red(pixel) > 200 && Color.green(pixel) > 200 && Color.blue(pixel) > 200);
            }
        }
        java.io.File file = new java.io.File(app.getFilesDir(), "local-view.png");
        try (java.io.FileOutputStream out = new java.io.FileOutputStream(file)) { screenshot.compress(Bitmap.CompressFormat.PNG, 100, out); }
        InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> app.findViewById(110).performClick());
        UiDevice device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation());
        assertTrue("In-app scanner did not open", device.wait(androidx.test.uiautomator.Until.hasObject(androidx.test.uiautomator.By.textContains("Scan the Trinix QR")), 10000)
            || device.hasObject(androidx.test.uiautomator.By.pkg("com.android.permissioncontroller")));
        device.pressBack();
    }
    @Test public void scanResultFillsLinkWithoutConnectingAndRejectsUnrelatedQr() {
        MainActivity app = activity.getActivity();
        EditText address = app.findViewById(MainActivity.ADDRESS_ID);
        String link = "mightymonitor://192.168.1.2:5000/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
        InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> {
            Intent result = new Intent().putExtra("SCAN_RESULT", link).putExtra("SCAN_RESULT_FORMAT", "QR_CODE");
            app.onActivityResult(com.google.zxing.integration.android.IntentIntegrator.REQUEST_CODE, Activity.RESULT_OK, result);
            assertEquals(link, address.getText().toString());
            assertEquals("Connect", ((android.widget.Button)app.findViewById(MainActivity.CONNECT_ID)).getText().toString());
            Intent invalid = new Intent().putExtra("SCAN_RESULT", "https://example.com").putExtra("SCAN_RESULT_FORMAT", "QR_CODE");
            app.onActivityResult(com.google.zxing.integration.android.IntentIntegrator.REQUEST_CODE, Activity.RESULT_OK, invalid);
            assertEquals(link, address.getText().toString());
            Intent pair = new Intent().putExtra("SCAN_RESULT", "trinix-pair://example").putExtra("SCAN_RESULT_FORMAT", "QR_CODE");
            app.onActivityResult(com.google.zxing.integration.android.IntentIntegrator.REQUEST_CODE, Activity.RESULT_OK, pair);
            assertEquals("trinix-pair://example", address.getText().toString());
            assertEquals("Connect", ((android.widget.Button)app.findViewById(MainActivity.CONNECT_ID)).getText().toString());
        });
    }
    @Test public void nearbyDiscoveryResolvesSharingDeviceAndRemovesStoppedService() throws Exception {
        MainActivity app = activity.getActivity();
        java.util.concurrent.atomic.AtomicBoolean found = new java.util.concurrent.atomic.AtomicBoolean();
        java.util.concurrent.atomic.AtomicBoolean removed = new java.util.concurrent.atomic.AtomicBoolean();
        NearbyDevices[] clients = new NearbyDevices[2];
        try (java.net.ServerSocket endpoint = new java.net.ServerSocket(0)) {
            InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> {
                clients[0] = new NearbyDevices(app, (devices, message) -> {
                    boolean present = devices.values().stream().anyMatch(d -> d.id.equals("0123456789abcdff") && d.name.equals("Local test phone") && d.route.endsWith(":" + endpoint.getLocalPort()));
                    if (present) found.set(true);
                    if (found.get() && !present) removed.set(true);
                });
                clients[1] = new NearbyDevices(app, (devices, message) -> {});
                clients[0].start();
                clients[1].advertise("0123456789abcdff", "Local test phone", endpoint.getLocalPort());
            });
            long deadline = System.currentTimeMillis() + 20000;
            while (!found.get() && System.currentTimeMillis() < deadline) Thread.sleep(100);
            assertTrue("Android DNS-SD did not resolve advertised sharing device", found.get());
            InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> clients[1].close());
            deadline = System.currentTimeMillis() + 10000;
            while (!removed.get() && System.currentTimeMillis() < deadline) Thread.sleep(100);
            assertTrue("Stopped sharing device remained discoverable", removed.get());
        } finally {
            InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> { for (NearbyDevices client : clients) if (client != null) client.close(); });
        }
    }
    @Test public void landscapeLayoutKeepsSurfaceAndConnectAvailable() throws Exception {
        MainActivity app = activity.getActivity();
        int previous = app.getRequestedOrientation();
        try {
            InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> app.setRequestedOrientation(android.content.pm.ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE));
            long deadline = System.currentTimeMillis() + 10000;
            while ((!((android.widget.Button)app.findViewById(MainActivity.CONNECT_ID)).isEnabled() || app.findViewById(MainActivity.VIDEO_ID).getHeight() <= 0) && System.currentTimeMillis() < deadline) Thread.sleep(100);
            assertTrue("Landscape video surface collapsed", app.findViewById(MainActivity.VIDEO_ID).getHeight() > 0);
            assertTrue("Connect disabled without a surface in landscape", app.findViewById(MainActivity.CONNECT_ID).isEnabled());
        } finally {
            InstrumentationRegistry.getInstrumentation().runOnMainSync(() -> app.setRequestedOrientation(previous));
        }
    }
}
