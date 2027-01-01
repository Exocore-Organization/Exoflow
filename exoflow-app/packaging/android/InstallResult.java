package dev.exocode.exocode_mobile;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.os.Build;
import android.widget.Toast;
import java.io.*;
import java.util.Arrays;

// Called only by the Rust verifier after a user requests installation.
public final class InstallResult extends BroadcastReceiver {
    static String install(Context context, File apk) {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        int sessionId = -1;
        try {
            PackageManager pm = context.getPackageManager();
            if (!pm.canRequestPackageInstalls())
                return "Allow ExoFlow in Android Settings > Install unknown apps, then retry.";
            if (!apk.isFile() || !apk.getCanonicalPath().startsWith(context.getFilesDir().getCanonicalPath() + "/"))
                return "The staged update is outside private storage.";
            String app = context.getPackageName();
            PackageInfo installed = pm.getPackageInfo(app, PackageManager.GET_SIGNING_CERTIFICATES);
            PackageInfo candidate = pm.getPackageArchiveInfo(apk.getPath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (candidate == null || !app.equals(candidate.packageName) ||
                    candidate.getLongVersionCode() <= installed.getLongVersionCode() ||
                    candidate.signingInfo == null || installed.signingInfo == null ||
                    !Arrays.equals(candidate.signingInfo.getApkContentsSigners(),
                                   installed.signingInfo.getApkContentsSigners()))
                return "Update identity, signing certificate or version does not match.";
            PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(
                    PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(app);
            params.setSize(apk.length());
            if (Build.VERSION.SDK_INT >= 31)
                params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
            sessionId = installer.createSession(params);
            try (PackageInstaller.Session session = installer.openSession(sessionId)) {
                try (InputStream in = new FileInputStream(apk);
                     OutputStream out = session.openWrite("base.apk", 0, apk.length())) {
                    byte[] block = new byte[65536];
                    int n;
                    while ((n = in.read(block)) > 0) out.write(block, 0, n);
                    session.fsync(out);
                }
                Intent result = new Intent(context, InstallResult.class).setAction("dev.exocode.exocode_mobile.UPDATE");
                int flags = PendingIntent.FLAG_UPDATE_CURRENT;
                // PackageInstaller fills status extras. Only the explicit non-exported receiver gets them.
                if (Build.VERSION.SDK_INT >= 31) flags |= PendingIntent.FLAG_MUTABLE;
                PendingIntent pending = PendingIntent.getBroadcast(context, sessionId, result, flags);
                session.commit(pending.getIntentSender());
            }
            return "";
        } catch (Exception interrupted) {
            if (sessionId >= 0) {
                try { installer.abandonSession(sessionId); } catch (RuntimeException ignored) {}
            }
            return "Android could not stage the update. Check free space and retry.";
        }
    }

    @Override public void onReceive(Context context, Intent result) {
        int status = result.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_SUCCESS) return;
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = result.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                try {
                    context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                    return;
                } catch (RuntimeException ignored) {}
            }
        }
        Toast.makeText(context, "Update not installed. Reopen ExoFlow to retry.", Toast.LENGTH_LONG).show();
    }
}
