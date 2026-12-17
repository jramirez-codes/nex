package io.github.jramirez_codes.nex;

import android.app.NativeActivity;
import android.content.Intent;
import android.os.Bundle;

/**
 * nex's activity: a NativeActivity that hands native code the links tapped while nex runs,
 * which NativeActivity itself drops (`onNewIntent`). Everything else is decided in Rust
 * (`src/platform/android/links.rs`). Built into the APK by `nex-android/build-apk.sh`.
 */
public final class NexActivity extends NativeActivity {
    /** Hands `intent` to native code. Registered by `links.rs` at start. */
    private static native void newIntent(Intent intent);

    @Override
    protected void onCreate(Bundle saved) {
        // Restored after Android ended the process: the intent is the one nex first started
        // with, not a new tap (a new one arrives through onNewIntent).
        if (saved != null) {
            setIntent(new Intent(Intent.ACTION_MAIN));
        }
        super.onCreate(saved);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        try {
            newIntent(intent);
        } catch (UnsatisfiedLinkError e) {
            // Native code isn't hooked up yet: it reads getIntent() when it starts.
        }
    }
}
