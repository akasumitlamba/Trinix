package com.mightymonitor.app;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.rule.ActivityTestRule;
import org.junit.Rule;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

/** Run with an isolated desktop host and its explicit confirmation controller. */
@RunWith(AndroidJUnit4.class)
public final class DesktopPairingTest {
    @Rule public ActivityTestRule<MainActivity> activity = new ActivityTestRule<>(MainActivity.class);
    @Test public void confirmsDesktopOfferAndReceivesVideoOverSavedDeviceTls() throws Exception {
        java.io.File directory = activity.getActivity().getFilesDir();
        String offer = new String(java.nio.file.Files.readAllBytes(new java.io.File(directory, "pc-offer").toPath()), java.nio.charset.StandardCharsets.UTF_8).trim();
        java.io.File approved = new java.io.File(directory, "pc-approved"); approved.delete();
        NativeBridge.beginPair(offer);
        long client = 0;
        try {
            long deadline = System.currentTimeMillis() + 30000;
            String status;
            do { status = NativeBridge.pairStatus(); assertFalse(status, status.startsWith("ERROR")); Thread.sleep(50); } while (!status.startsWith("CODE ") && System.currentTimeMillis() < deadline);
            assertTrue("No pairing code", status.startsWith("CODE "));
            java.nio.file.Files.write(new java.io.File(directory, "android-code").toPath(), status.substring(5).getBytes(java.nio.charset.StandardCharsets.UTF_8));
            while (!approved.exists() && System.currentTimeMillis() < deadline) Thread.sleep(50);
            assertTrue("Desktop controller did not verify matching codes", approved.exists());
            NativeBridge.decidePair(true);
            do { status = NativeBridge.pairStatus(); assertFalse(status, status.startsWith("ERROR")); Thread.sleep(50); } while (!status.startsWith("DONE ") && System.currentTimeMillis() < deadline);
            assertTrue("Pairing did not save device", status.startsWith("DONE paired://"));
            String endpoint = status.substring(5); NativeBridge.cancelPair();
            client = NativeBridge.connect(endpoint);
            boolean configured = false, frame = false;
            while (!frame && System.currentTimeMillis() < deadline) {
                byte[] event = NativeBridge.poll(client);
                if (event == null) { Thread.sleep(10); continue; }
                assertNotEquals("Saved device authentication failed", 5, event[0]);
                if (event[0] == 2) configured = true;
                if (event[0] == 3) frame = true;
            }
            assertTrue("No desktop H.264 frames over Android paired TLS", configured && frame);
        } finally { if (client != 0) NativeBridge.disconnect(client); NativeBridge.cancelPair(); }
    }
}
