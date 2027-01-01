package dev.exocode.exocode_mobile;

import android.app.*;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.content.res.AssetManager;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.os.*;
import android.system.Os;
import java.net.InetAddress;

// A private process owns the supervisor. Never retain a window, prompt or tool call.
public final class AgentService extends Service {
    static { System.loadLibrary("exoflow_app"); }
    private static final String CHANNEL = "agent-work";
    private static final int ID = 3001;
    static final String START = "dev.exocode.exocode_mobile.START";
    private static final String STOP = "dev.exocode.exocode_mobile.STOP";
    private volatile boolean stopping;
    private boolean active;
    private SharedPreferences session;
    private final Handler main = new Handler(Looper.getMainLooper());
    private native void runEngine(AssetManager assets, String libs, boolean install, long free);
    private static native void cancelWork();
    private static native void resetCancellation();

    static boolean canNotify(NotificationManager manager) {
        NotificationChannel channel = manager.getNotificationChannel(CHANNEL);
        return manager.areNotificationsEnabled() &&
                (channel == null || channel.getImportance() != NotificationManager.IMPORTANCE_NONE);
    }

    private Notification notification(String status) {
        int pending = PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), pending);
        PendingIntent stop = PendingIntent.getService(this, 1, new Intent(this, AgentService.class)
                .setAction(STOP), pending);
        Notification.Builder note = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_agent).setContentTitle("ExoFlow Agent")
                .setContentText(status).setVisibility(Notification.VISIBILITY_PRIVATE)
                .setOngoing(true).setOnlyAlertOnce(true).setContentIntent(open)
                .addAction(new Notification.Action.Builder(null, "Stop engine", stop).build());
        if (Build.VERSION.SDK_INT >= 31) note.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        return note.build();
    }

    // Called from the native supervisor on state transitions only.
    public void showStatus(String status) {
        main.post(() -> {
            if (!active || stopping) return;
            try {
                getSystemService(NotificationManager.class).notify(ID, notification(status));
            } catch (RuntimeException unavailable) {
                cancel();
            }
        });
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public void onCreate() {
        super.onCreate();
        session = getSharedPreferences("engine-lifecycle", MODE_PRIVATE);
        try {
            Os.setenv("HOME", getFilesDir().getAbsolutePath(), true);
            Os.setenv("TMPDIR", getCacheDir().getAbsolutePath(), true);
        } catch (Exception unavailable) {
            stopping = true;
        }
    }

    // START_STICKY can deliver a null intent after process eviction. Only recover
    // a previously requested session, never provision again or loop on bad images.
    private boolean authorize(boolean recovery) {
        long now = SystemClock.elapsedRealtime();
        long first = session.getLong("window", 0);
        boolean reset = !recovery || now < first || now - first >= 120000;
        int count = reset ? 0 : session.getInt("restarts", 0);
        if (recovery && (!session.getBoolean("enabled", false) || count >= 3)) return false;
        return session.edit().putBoolean("enabled", true).putLong("window", reset ? now : first)
                .putInt("restarts", recovery ? count + 1 : 0).commit();
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (stopping || (intent != null && !START.equals(intent.getAction()))) {
            cancel();
            return START_NOT_STICKY;
        }
        if (active) return START_STICKY;
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, "Ubuntu session",
                NotificationManager.IMPORTANCE_LOW));
        if (!canNotify(manager) || !authorize(intent == null)) {
            finish();
            return START_NOT_STICKY;
        }
        try {
            Notification note = notification("Starting local engine…");
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(ID, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
            } else {
                startForeground(ID, note);
            }
            boolean install = intent != null && intent.getBooleanExtra("install", false);
            active = true;
            resetCancellation();
            new Thread(() -> {
                try {
                    if (!stopping) runEngine(getAssets(), getApplicationInfo().nativeLibraryDir,
                            install, getFilesDir().getUsableSpace());
                } finally {
                    main.post(this::finish);
                }
            }, "exoflow-engine").start();
            return START_STICKY;
        } catch (RuntimeException unavailable) {
            finish();
            return START_NOT_STICKY;
        }
    }

    private void cancel() {
        stopping = true;
        session.edit().clear().commit();
        cancelWork();
        if (!active) finish();
    }

    private void finish() {
        active = false;
        stopping = true;
        session.edit().clear().commit();
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override public void onDestroy() {
        if (active) cancel();
        super.onDestroy();
    }

    @Override public void onTimeout(int id, int type) {
        cancel();
        finish();
    }

    public String networkDns() {
        ConnectivityManager network = getSystemService(ConnectivityManager.class);
        LinkProperties info = network.getLinkProperties(network.getActiveNetwork());
        StringBuilder result = new StringBuilder();
        if (info != null) {
            for (InetAddress address : info.getDnsServers()) {
                result.append(address.getHostAddress()).append('\n');
            }
        }
        return result.toString();
    }

}
