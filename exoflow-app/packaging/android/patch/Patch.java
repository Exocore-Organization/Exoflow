package org.exocore.exoflowpatch;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.view.Gravity;
import android.widget.*;
import java.io.*;
import java.security.MessageDigest;

public final class Patch extends Activity {
    static { System.loadLibrary("patch"); }
    private static native boolean rebuild(int base, int output);
    private TextView message;
    private Button save;
    private File staged;
    private static final boolean NEW_ID = !Release.BASE_PACKAGE.equals("org.exocore.exoflow");

    private TextView line(LinearLayout layout, String value, int size) {
        TextView label = new TextView(this);
        label.setText(value);
        label.setTextSize(size);
        label.setPadding(0,20,0,20);
        layout.addView(label);
        return label;
    }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        staged = new File(getCacheDir(), "verified.apk");
        ScrollView page = new ScrollView(this);
        page.setFillViewport(true);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setGravity(Gravity.CENTER_VERTICAL);
        int pad = Math.round(24 * getResources().getDisplayMetrics().density);
        content.setPadding(pad,pad*2,pad,pad*2);
        line(content, "ExoFlow Patch", 26);
        line(content, "Build " + Release.BASE + "  →  v" + Release.VERSION + "  ·  ARM64", 17);
        line(content, NEW_ID
                ? "Stop the old engine first. This installs a separate ExoFlow app. Chats and files stay in the old app. Keep it installed."
                : "Stop the ExoFlow engine first. This offline patch uses the installed app to rebuild the signed update. Keep ExoFlow installed.", 16);
        message = line(content, "Choose Downloads when prompted. Open the saved APK to install.", 15);
        save = new Button(this);
        save.setText("Prepare update");
        content.addView(save);
        save.setOnClickListener(v -> {
            save.setEnabled(false);
            message.setText("Checking the installed app…");
            new Thread(this::prepare).start();
        });
        page.addView(content);
        setContentView(page);
    }

    private static boolean matches(File file, String expected) throws Exception {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        try (InputStream in = new FileInputStream(file)) {
            byte[] buf = new byte[65536];
            int n;
            while ((n=in.read(buf)) != -1) hash.update(buf,0,n);
        }
        StringBuilder actual = new StringBuilder();
        for (byte b : hash.digest()) actual.append(String.format("%02x", b & 255));
        return actual.toString().equals(expected);
    }

    private void status(String text) {
        runOnUiThread(() -> { message.setText(text); save.setEnabled(true); });
    }

    private void prepare() {
        try {
            ApplicationInfo app = getPackageManager().getApplicationInfo(Release.BASE_PACKAGE, 0);
            File base = new File(app.sourceDir);
            if ((app.splitSourceDirs != null && app.splitSourceDirs.length != 0)
                    || !matches(base, Release.BEFORE)) {
                status("This patch requires the exact official ARM64 build " + Release.BASE + ". No changes made.");
                return;
            }
            runOnUiThread(() -> message.setText("Building and verifying v" + Release.VERSION + "…"));
            try (ParcelFileDescriptor in = ParcelFileDescriptor.open(base, ParcelFileDescriptor.MODE_READ_ONLY);
                 ParcelFileDescriptor out = ParcelFileDescriptor.open(staged, ParcelFileDescriptor.MODE_CREATE |
                         ParcelFileDescriptor.MODE_TRUNCATE | ParcelFileDescriptor.MODE_WRITE_ONLY)) {
                if (!rebuild(in.getFd(), out.getFd())) throw new IOException();
            }
            if (!matches(staged, Release.AFTER)) throw new IOException();
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) return;
                message.setText("Verified. Save the APK to Downloads.");
                Intent pick = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("application/vnd.android.package-archive")
                        .putExtra(Intent.EXTRA_TITLE, "ExoFlow-" + Release.VERSION + "-ARM64.apk");
                try { startActivityForResult(pick, 1); }
                catch (RuntimeException e) { status("No system file picker available. Use the full APK."); }
            });
        } catch (android.content.pm.PackageManager.NameNotFoundException e) {
            status("ExoFlow release app not found on this device.");
        } catch (Exception e) { status("Could not verify the update. Check storage and try again."); }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request,result,data);
        if (request != 1 || result != RESULT_OK || data == null || data.getData() == null) {
            status("Save cancelled. ExoFlow is unchanged.");
            return;
        }
        Uri uri = data.getData();
        message.setText("Saving signed APK…");
        new Thread(() -> {
            try {
                if (!matches(staged, Release.AFTER)) throw new IOException();
                try (InputStream in = new FileInputStream(staged);
                     OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                    byte[] buf = new byte[65536];
                    int n;
                    while ((n=in.read(buf)) != -1) out.write(buf,0,n);
                }
                staged.delete();
                status("Saved. Open the APK from Files and choose " + (NEW_ID ? "Install" : "Update") + ". Remove ExoFlow Patch after installation.");
            } catch (Exception e) { status("Save failed. Free some space and try again."); }
        }).start();
    }
}
