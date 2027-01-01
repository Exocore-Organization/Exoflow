package org.exocore.exoflow;

import android.app.NativeActivity;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.system.Os;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Toast;

// The Rust application owns the GUI and supervisor. The Ubuntu process owns the agent.
public final class MainActivity extends NativeActivity {
    static { System.loadLibrary("exoflow_app"); }

    private static native void viewport(int left, int top, int right, int bottom,
                                        float density, float fontScale);
    static native void serviceStatus(int result);
    private static final int NOTICE_REQUEST = 81;
    private boolean resumed;
    private boolean asked, requesting, install;
    private boolean wantService;

    @Override protected void onCreate(Bundle state) {
        try {
            // Set app-private paths before NativeActivity starts the Rust event loop.
            Os.setenv("HOME", getFilesDir().getAbsolutePath(), true);
            Os.setenv("TMPDIR", getCacheDir().getAbsolutePath(), true);
        } catch (Exception e) {
            throw new IllegalStateException("Could not open private storage", e);
        }
        super.onCreate(state);
        View decor = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            int l = 0, t = 0, r = 0, b = 0;
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets pads = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                l = pads.left; t = pads.top; r = pads.right; b = pads.bottom;
            }
            viewport(l, t, r, b, getResources().getDisplayMetrics().density,
                    getResources().getConfiguration().fontScale);
            return view.onApplyWindowInsets(insets);
        });
        decor.requestApplyInsets();
    }

    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        getWindow().getDecorView().requestApplyInsets();
    }

    // NativeActivity waits synchronously for the renderer on shutdown.
    // Never leave a wedged, single-use winit loop behind for the next launch.
    private void exitRenderer() {
        if (android.app.Application.getProcessName().equals(getPackageName() + ":ui")) {
            android.os.Process.killProcess(android.os.Process.myPid());
        }
    }

    @Override protected void onDestroy() {
        new Thread(() -> {
            android.os.SystemClock.sleep(2000);
            exitRenderer();
        }, "ExoFlow UI teardown").start();
        try {
            super.onDestroy();
        } finally {
            exitRenderer();
        }
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        refreshSurface();
    }

    private void refreshSurface() {
        View decor = getWindow().getDecorView();
        decor.requestApplyInsets();
        decor.requestLayout();
        decor.postInvalidateOnAnimation();
        refreshRenderer();
    }

    private static native void refreshRenderer();

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        refreshSurface();
        if (wantService) requestService();
    }
    @Override protected void onPause() {
        resumed = false;
        super.onPause();
    }
    // JNI callers can be on the Rust render thread.
    public boolean copyChatText(String text) {
        try {
            android.content.ClipboardManager clipboard =
                    getSystemService(android.content.ClipboardManager.class);
            if (clipboard == null || text == null || text.isEmpty()) return false;
            clipboard.setPrimaryClip(android.content.ClipData.newPlainText("ExoFlow", text));
            return true;
        } catch (RuntimeException unavailable) {
            return false;
        }
    }

    // Only called for an explicit Paste tap. Never resolve clipboard URIs or intents.
    private static final int PET_IMAGE = 315;
    private final java.util.concurrent.atomic.AtomicReference<String> petResult =
            new java.util.concurrent.atomic.AtomicReference<>("");

    public String petImage(boolean launch) {
        if (launch) {
            petResult.set("");
            runOnUiThread(() -> {
                try {
                    Intent pick = new Intent(Intent.ACTION_GET_CONTENT)
                            .addCategory(Intent.CATEGORY_OPENABLE).setType("image/*");
                    startActivityForResult(pick, PET_IMAGE);
                } catch (RuntimeException e) { petResult.set("error"); }
            });
        }
        return petResult.getAndSet("");
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PET_IMAGE) return;
        if (result != RESULT_OK || data == null || data.getData() == null) {
            petResult.set("cancel");
            return;
        }
        final android.net.Uri uri = data.getData();
        new Thread(() -> {
            try (java.io.InputStream stream = getContentResolver().openInputStream(uri)) {
                if (!"content".equals(uri.getScheme()) || stream == null) throw new java.io.IOException();
                java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
                byte[] chunk = new byte[8192];
                for (int n; (n = stream.read(chunk)) != -1;) {
                    if (out.size() + n > 8 * 1024 * 1024) throw new java.io.IOException();
                    out.write(chunk, 0, n);
                }
                android.graphics.ImageDecoder.Source src = android.graphics.ImageDecoder.createSource(
                        java.nio.ByteBuffer.wrap(out.toByteArray()));
                android.graphics.Bitmap image = android.graphics.ImageDecoder.decodeBitmap(src,
                        (decoder, info, source) -> {
                            decoder.setAllocator(android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE);
                            decoder.setTargetSize(16,16);
                        });
                StringBuilder pixels = new StringBuilder(2048);
                for (int y=0;y<16;y++) for (int x=0;x<16;x++)
                    pixels.append(String.format(java.util.Locale.ROOT,"%08x",image.getPixel(x,y)));
                petResult.set(pixels.toString());
            } catch (Exception e) { petResult.set("error"); }
        }, "pet-reference").start();
    }

    public String pairingClipboardText() {
        try {
            android.content.ClipboardManager clipboard =
                    getSystemService(android.content.ClipboardManager.class);
            android.content.ClipData data = clipboard.getPrimaryClip();
            if (data == null || data.getItemCount() != 1) return "";
            CharSequence text = data.getItemAt(0).getText();
            return text != null && text.length() <= 16384 ? text.toString() : "";
        } catch (SecurityException e) {
            return "";
        }
    }

    public void taskActive(boolean active, boolean setup) {
        runOnUiThread(() -> {
            if (active && (isFinishing() || isDestroyed())) { serviceStatus(3); return; }
            wantService = active;
            if (!wantService) {
                stopService(new Intent(this, AgentService.class));
                serviceStatus(0);
                return;
            }
            install = setup;
            requestService();
        });
    }
    private void requestService() {
        if (!wantService || requesting) return;
        if (!resumed) return;
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) {
            if (!asked) {
                asked = requesting = true;
                requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, NOTICE_REQUEST);
            } else { wantService = false; serviceStatus(2); }
            return;
        }
        wantService = false;
        if (!AgentService.canNotify(getSystemService(NotificationManager.class))) {
            serviceStatus(2);
            return;
        }
        try {
            startForegroundService(new Intent(this, AgentService.class)
                    .setAction(AgentService.START).putExtra("install", install));
        } catch (RuntimeException unavailable) {
            serviceStatus(3);
        }
    }
    @Override public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        super.onRequestPermissionsResult(request, names, results);
        if (request != NOTICE_REQUEST) return;
        requesting = false;
        if (!wantService) return;
        if (results.length == 0 || results[0] != PackageManager.PERMISSION_GRANTED) {
            wantService = false;
            serviceStatus(2);
        }
        else requestService();
    }

    public boolean openAppSettings() {
        try {
            startActivity(new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    android.net.Uri.parse("package:" + getPackageName())));
            return true;
        } catch (RuntimeException unavailable) {
            return false;
        }
    }

    public String nativeDirectory() { return getApplicationInfo().nativeLibraryDir; }
    public long freeSpace() { return getFilesDir().getUsableSpace(); }

    public String installedPackage() {
        String[] splits = getApplicationInfo().splitSourceDirs;
        return splits == null || splits.length == 0 ? getApplicationInfo().sourceDir : "";
    }
    public long installedBuild() throws PackageManager.NameNotFoundException {
        return getPackageManager().getPackageInfo(getPackageName(), 0).getLongVersionCode();
    }
    public String requestInstall(String path) {
        return InstallResult.install(this, new java.io.File(path));
    }

    public void startupError() {
        runOnUiThread(() -> {
            Toast.makeText(this, "ExoFlow startup failed. Check storage and graphics support.", Toast.LENGTH_LONG).show();
            finish();
        });
    }
}
