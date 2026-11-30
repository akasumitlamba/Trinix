package com.mightymonitor.app;

import android.content.Context;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Handler;
import android.os.Looper;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.LinkedHashMap;
import java.util.Map;

/** Android DNS-SD lifecycle. Advertisements contain public routes, never links. */
final class NearbyDevices implements AutoCloseable {
    static final String TYPE = "_mightymonitor._tcp.";
    interface Listener { void changed(Map<String, Device> devices, String message); }
    static final class Device {
        final String name, id, route;
        Device(String name, String id, String route) { this.name = name; this.id = id; this.route = route; }
    }
    private final NsdManager manager;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Listener listener;
    private final String ownId;
    private final Map<String, Device> devices = new LinkedHashMap<>();
    private final ArrayDeque<NsdServiceInfo> pending = new ArrayDeque<>();
    private NsdManager.DiscoveryListener discovery;
    private NsdManager.RegistrationListener registration;
    private boolean closed, resolving;
    private int generation;
    private final java.util.Set<String> present = new java.util.HashSet<>();
    NearbyDevices(Context context, Listener listener) { manager = context.getSystemService(NsdManager.class); this.listener = listener; ownId = NativeBridge.deviceId(); }
    void start() {
        if (closed || discovery != null) return;
        final int token = ++generation;
        discovery = new NsdManager.DiscoveryListener() {
            public void onDiscoveryStarted(String type) { main.post(() -> { if (token == generation) publish("Looking for sharing devices…"); }); }
            public void onServiceFound(NsdServiceInfo info) { main.post(() -> { if (!closed && token == generation && pending.size() < 64) { present.add(info.getServiceName()); pending.add(info); resolveNext(); } }); }
            public void onServiceLost(NsdServiceInfo info) { main.post(() -> { if (token != generation) return; present.remove(info.getServiceName()); pending.removeIf(p -> p.getServiceName().equals(info.getServiceName())); devices.remove(info.getServiceName()); publish(""); }); }
            public void onDiscoveryStopped(String type) { }
            public void onStartDiscoveryFailed(String type, int code) { main.post(() -> { if (token != generation) return; stop(); publish("Nearby search unavailable. Use Scan QR or paste a link."); }); }
            public void onStopDiscoveryFailed(String type, int code) { }
        };
        try { manager.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, discovery); }
        catch (RuntimeException error) { discovery = null; publish("Nearby search unavailable. Use Scan QR or paste a link."); }
    }
    void refresh() { stop(); devices.clear(); pending.clear(); start(); }
    private void resolveNext() {
        if (closed || resolving || pending.isEmpty()) return;
        NsdServiceInfo service = pending.remove(); resolving = true;
        final int token = generation;
        manager.resolveService(service, new NsdManager.ResolveListener() {
            public void onResolveFailed(NsdServiceInfo info, int code) { main.post(() -> { resolving = false; resolveNext(); }); }
            public void onServiceResolved(NsdServiceInfo info) { main.post(() -> {
                resolving = false;
                if (!closed && token == generation && present.contains(info.getServiceName()) && info.getHost() != null && info.getPort() > 0 && info.getPort() <= 65535 && devices.size() < 64) {
                    String name = attr(info, "name"), id = attr(info, "id"), wire = attr(info, "wire");
                    java.net.InetAddress ip = info.getHost();
                    if (!id.equals(ownId) && id.matches("[0-9a-f]{1,16}") && wire.equals("3") && name.matches("[A-Za-z0-9 _-]{1,40}") && (ip instanceof java.net.Inet4Address ? (ip.isSiteLocalAddress() || ip.isLinkLocalAddress()) : (ip.getAddress()[0] & 0xfe) == 0xfc) && !ip.isLoopbackAddress()) {
                        String host = ip.getHostAddress();
                        String route = (host.contains(":") ? "[" + host + "]" : host) + ":" + info.getPort();
                        devices.put(info.getServiceName(), new Device(name, id, route)); publish("");
                    }
                }
                resolveNext();
            }); }
        });
    }
    private static String attr(NsdServiceInfo info, String key) { byte[] b = info.getAttributes().get(key); return b == null || b.length > 128 ? "" : new String(b, StandardCharsets.UTF_8); }
    private void publish(String message) { if (!closed) listener.changed(new LinkedHashMap<>(devices), message); }
    void advertise(String id, String name, int port) {
        NsdServiceInfo info = new NsdServiceInfo(); info.setServiceType(TYPE); info.setServiceName(name + "-" + id); info.setPort(port);
        info.setAttribute("name", name); info.setAttribute("id", id); info.setAttribute("wire", "3");
        registration = new NsdManager.RegistrationListener() {
            public void onServiceRegistered(NsdServiceInfo service) { }
            public void onRegistrationFailed(NsdServiceInfo service, int code) { main.post(() -> publish("Nearby visibility unavailable. Copy a connection link instead.")); }
            public void onServiceUnregistered(NsdServiceInfo service) { }
            public void onUnregistrationFailed(NsdServiceInfo service, int code) { }
        };
        manager.registerService(info, NsdManager.PROTOCOL_DNS_SD, registration);
    }
    private void stop() { generation++; present.clear(); if (discovery != null) { try { manager.stopServiceDiscovery(discovery); } catch (IllegalArgumentException ignored) { } discovery = null; } }
    public void close() { closed = true; stop(); pending.clear(); devices.clear(); if (registration != null) { try { manager.unregisterService(registration); } catch (IllegalArgumentException ignored) { } registration = null; } }
}
