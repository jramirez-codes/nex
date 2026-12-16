package io.github.jramirez_codes.nex;

import android.app.Activity;
import android.graphics.PixelFormat;
import android.os.Build;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;

import java.util.function.Consumer;

/**
 * The window over the wallpaper: gives it an alpha channel and, on Android 12+, has the system
 * blur what is behind it.
 *
 * The blur is the window manager's blur-behind (`FLAG_BLUR_BEHIND`), not
 * `Window.setBackgroundBlurRadius`: that one is drawn by the window's views, and NativeActivity
 * takes the window's surface away from them, so it would never show.
 *
 * Loaded at run time from the dex built into nex (see `platform/android/backdrop.rs`).
 */
public final class NexBackdrop {
    private static final float BLUR_DP = 40;

    /** Whether the system's blur is on behind the window. */
    static native void blurChanged(boolean blurred);

    // All of these belong to the UI thread.
    private static boolean wanted;
    private static Activity host;
    private static Consumer<Boolean> listener;

    /** Make the window see-through, and blur behind it (`on`) or stop. */
    public static void set(final Activity activity, final boolean on) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                wanted = on;
                // NativeActivity asks for RGB_565, which has no alpha.
                activity.getWindow().setFormat(PixelFormat.TRANSLUCENT);
                if (Build.VERSION.SDK_INT < 31) {
                    return;
                }
                if (host != activity) {
                    listen(activity);
                }
                apply(activity, activity.getWindowManager().isCrossWindowBlurEnabled());
            }
        });
    }

    /** Follow the system turning window blurs on and off, until the activity's window goes.
     *  The system holds the listener for the whole process, so it must be removed. */
    private static void listen(final Activity activity) {
        host = activity;
        final WindowManager wm = activity.getWindowManager();
        final Consumer<Boolean> added = new Consumer<Boolean>() {
            @Override
            public void accept(Boolean enabled) {
                apply(activity, enabled);
            }
        };
        listener = added;
        wm.addCrossWindowBlurEnabledListener(activity.getMainExecutor(), added);
        activity.getWindow().getDecorView().addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override
            public void onViewAttachedToWindow(View v) {
            }

            @Override
            public void onViewDetachedFromWindow(View v) {
                v.removeOnAttachStateChangeListener(this);
                wm.removeCrossWindowBlurEnabledListener(added);
                if (listener == added) {
                    listener = null;
                    host = null;
                }
            }
        });
    }

    private static void apply(Activity activity, boolean enabled) {
        boolean blur = wanted && enabled;
        Window window = activity.getWindow();
        if (blur) {
            WindowManager.LayoutParams params = window.getAttributes();
            params.setBlurBehindRadius(Math.round(BLUR_DP * activity.getResources().getDisplayMetrics().density));
            window.setAttributes(params);
            window.addFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND);
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND);
        }
        blurChanged(blur);
    }
}
