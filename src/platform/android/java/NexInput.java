package io.github.jramirez_codes.nex;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.database.Cursor;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputContentInfo;
import android.view.inputmethod.InputMethodManager;

import java.io.ByteArrayOutputStream;
import java.io.FileNotFoundException;
import java.io.InputStream;

/**
 * The view the on-screen keyboard types into. NativeActivity's own view gives the keyboard no
 * InputConnection, so text a keyboard commits in one go (a paste from its clipboard history, a
 * suggestion, an emoji) reaches native code as a key event whose characters the NDK can't read.
 * This view's connection hands text to nex instead (`type`, `commit`). Keys the keyboard sends
 * as key events (Enter, Backspace on an empty field) still go to nex's input queue as before,
 * since NativeActivity owns the window's input.
 *
 * The view says it is a text field, which is what keyboards want before they offer glide
 * (swipe) typing. A glided word arrives as composing text that the keyboard keeps revising
 * until it settles; nex types it into the terminal as it goes, taking back with Backspace what
 * a revision changed (`sent` is what is on the terminal so far), and nex types a space after
 * it once it's committed (`wordDone`). The field itself is always left empty, so the keyboard
 * never tries to edit text that is already in the terminal, and Backspace with nothing
 * composing arrives as a plain key event. The field shows the keyboard's suggestion strip, for
 * its clipboard chip, but asks for no autocorrection (see `onCreateInputConnection`).
 *
 * An image the keyboard commits (its suggestion of a just-copied screenshot) is read on a
 * thread of its own and handed to nex as it is (`commitImage`). The same helpers read an image
 * off the system clipboard for `platform/android/clipboard.rs`.
 *
 * Loaded at run time from the dex built into nex (see `platform/android/keyboard.rs`).
 */
public final class NexInput extends View {
    private static NexInput view;

    /** The largest image read; the same as `MAX_IMAGE_BYTES` in `src/platform/files/pasted_image.rs`. */
    static final int MAX_IMAGE_BYTES = 64 * 1024 * 1024;

    /** Take back `delete` characters, then type `text` (typing, glide, a suggestion);
     *  `composing` when it's the word the keyboard is still composing. */
    static native void type(int delete, String text, boolean composing);

    /** The keyboard `committed` the word it was composing, or gave it up. nex types a space
     *  after a glided word, since the empty field leaves the keyboard no word to space after. */
    static native void wordDone(boolean committed);

    /** Text the keyboard committed in one go that isn't typing: a paste from its clipboard. */
    static native void commit(String text);

    /** An image the keyboard committed; `mime` and `name` may be null. */
    static native void commitImage(byte[] bytes, String mime, String name);

    /** An image the keyboard committed couldn't be read, and `why`. */
    static native void imageFailed(String why);

    /** The on-screen keyboard came up or went away (including by the back gesture). */
    static native void imeVisible(boolean visible);

    /** What nex was last told about the keyboard, so it hears only of changes. */
    private static Boolean lastVisible;

    /** The composing text already typed into the terminal. */
    private static String sent = "";

    private NexInput(Context context) {
        super(context);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return true;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        // A plain single-line text field. Keyboards offer glide typing only in a text field.
        //
        // Suggestions stay ON (no TYPE_TEXT_FLAG_NO_SUGGESTIONS): Gboard hides its suggestion
        // strip in a no-suggestions field, and the strip is where its clipboard chip (the
        // thumbnail of a just-copied screenshot, or the text just copied) appears. Tapping that
        // chip is how an image reaches `commitContent` and a copied text reaches `commit`.
        //
        // Autocorrect stays OFF by leaving out TYPE_TEXT_FLAG_AUTO_CORRECT and
        // TYPE_TEXT_FLAG_MULTI_LINE: keyboards built on AOSP's LatinIME, Gboard among them, turn
        // autocorrection off in a single-line field that doesn't ask for it, while still showing
        // suggestions. So what is typed reaches the terminal as typed; a suggestion only replaces
        // the composing word when the user taps it, which comes back through setComposingText /
        // commitText and is retyped (`retype`) like any other revision of that word.
        //
        // No IME_FLAG_NO_PERSONALIZED_LEARNING: Gboard reads it as incognito, which can hide
        // the clipboard chip too.
        out.inputType = InputType.TYPE_CLASS_TEXT;
        out.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | EditorInfo.IME_ACTION_NONE;
        out.initialSelStart = 0;
        out.initialSelEnd = 0;
        // So keyboards (Gboard's clipboard chip) offer images, which arrive in `commitContent`.
        // Also under the keys androidx's (and the old support library's) EditorInfoCompat
        // reads, for keyboards that look there rather than at the field.
        String[] images = {"image/png", "image/jpeg", "image/webp", "image/gif", "image/*"};
        out.contentMimeTypes = images;
        if (out.extras == null) {
            out.extras = new Bundle();
        }
        out.extras.putStringArray("androidx.core.view.inputmethod.EditorInfoCompat.CONTENT_MIME_TYPES", images);
        out.extras.putStringArray("android.support.v13.view.inputmethod.EditorInfoCompat.CONTENT_MIME_TYPES", images);
        final Context context = getContext();
        sent = "";
        wordDone(false);
        return new BaseInputConnection(this, false) {
            @Override
            public boolean setComposingText(CharSequence text, int newCursorPosition) {
                retype(text == null ? "" : text.toString(), true);
                return true;
            }

            @Override
            public boolean commitText(CharSequence text, int newCursorPosition) {
                String t = text == null ? "" : text.toString();
                if (sent.isEmpty() && isPaste(t)) {
                    commit(t);
                } else {
                    retype(t, false);
                }
                sent = "";
                wordDone(true);
                return true;
            }

            @Override
            public boolean commitContent(final InputContentInfo info, int flags, Bundle opts) {
                if ((flags & InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION) != 0) {
                    try {
                        info.requestPermission();
                    } catch (Exception e) {
                        imageFailed("the keyboard didn't let nex read the image");
                        return true;
                    }
                }
                final String uri = info.getContentUri().toString();
                ClipDescription description = info.getDescription();
                final String mime = description.getMimeTypeCount() > 0 ? description.getMimeType(0) : null;
                // Never on the UI thread: a big screenshot takes a while to read.
                new Thread(new Runnable() {
                    @Override
                    public void run() {
                        try {
                            Object read = readImage(context, uri, MAX_IMAGE_BYTES);
                            if (read instanceof byte[]) {
                                commitImage((byte[]) read, mime, displayName(context, uri));
                            } else {
                                imageFailed((String) read);
                            }
                        } finally {
                            try {
                                info.releasePermission();
                            } catch (Exception e) {
                                // Nothing to give back.
                            }
                        }
                    }
                }, "nex-image").start();
                return true;
            }

            @Override
            public boolean finishComposingText() {
                sent = "";
                wordDone(true);
                return true;
            }

            @Override
            public boolean setComposingRegion(int start, int end) {
                // The field is empty, so there is no earlier text to pick up again.
                sent = "";
                wordDone(true);
                return true;
            }

            @Override
            public CharSequence getTextBeforeCursor(int n, int flags) {
                return "";
            }

            @Override
            public CharSequence getTextAfterCursor(int n, int flags) {
                return "";
            }

            @Override
            public boolean deleteSurroundingText(int before, int after) {
                deleteBack(before);
                return true;
            }

            @Override
            public boolean deleteSurroundingTextInCodePoints(int before, int after) {
                deleteBack(before);
                return true;
            }

            @Override
            public boolean performEditorAction(int action) {
                sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER));
                sendKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER));
                return true;
            }
        };
    }

    /** Make the terminal show `text` where it shows `sent`: Backspace over what differs, then
     *  type the rest. */
    private static void retype(String text, boolean composing) {
        int common = 0;
        int max = Math.min(sent.length(), text.length());
        while (common < max && sent.charAt(common) == text.charAt(common)) {
            common++;
        }
        // Don't split a surrogate pair.
        if (common > 0 && Character.isHighSurrogate(sent.charAt(common - 1))) {
            common--;
        }
        int delete = sent.codePointCount(common, sent.length());
        String add = text.substring(common);
        if (delete > 0 || !add.isEmpty()) {
            type(delete, add, composing);
        }
        sent = text;
    }

    /** Backspace `count` characters, from what is composing first. */
    private static void deleteBack(int count) {
        if (count <= 0) {
            return;
        }
        int composed = sent.codePointCount(0, sent.length());
        int fromSent = Math.min(count, composed);
        if (fromSent > 0) {
            sent = sent.substring(0, sent.offsetByCodePoints(0, composed - fromSent));
        }
        type(count, "", false);
    }

    /** Whether committed text is a paste rather than typing: more than one character that
     *  isn't a single word (a glided word or a suggestion, maybe with a space after it). */
    private static boolean isPaste(String t) {
        if (t.codePointCount(0, t.length()) <= 1) {
            return false;
        }
        return !t.matches("[\\p{L}\\p{N}'\u2019-]+ ?");
    }

    /** Whether the clipboard holds an image. Only the clip's description is read, so it's cheap
     *  and Android shows no "pasted from your clipboard" notice for asking. */
    public static boolean clipboardHasImage(Context c) {
        try {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipDescription description = cm.getPrimaryClipDescription();
            return description != null && description.hasMimeType("image/*");
        } catch (Exception e) {
            return false;
        }
    }

    /** The first image on the clipboard as `{uri, mime}`, or null when there is none. */
    public static String[] clipboardImage(Context c) {
        try {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipData clip = cm.getPrimaryClip();
            if (clip == null) {
                return null;
            }
            String described = null;
            ClipDescription description = clip.getDescription();
            for (int i = 0; i < description.getMimeTypeCount() && described == null; i++) {
                if (description.getMimeType(i).startsWith("image/")) {
                    described = description.getMimeType(i);
                }
            }
            for (int i = 0; i < clip.getItemCount(); i++) {
                Uri uri = clip.getItemAt(i).getUri();
                if (uri == null) {
                    continue;
                }
                String type = null;
                try {
                    type = c.getContentResolver().getType(uri);
                } catch (Exception e) {
                    // The description's type stands in.
                }
                if (type == null) {
                    type = described;
                }
                if (type != null && type.startsWith("image/")) {
                    return new String[] {uri.toString(), type};
                }
            }
            return null;
        } catch (Exception e) {
            return null;
        }
    }

    /** The file name the app that offers `uri` gives it, or null. */
    public static String displayName(Context c, String uri) {
        String[] columns = {OpenableColumns.DISPLAY_NAME};
        try (Cursor cursor = c.getContentResolver().query(Uri.parse(uri), columns, null, null, null)) {
            return cursor != null && cursor.moveToFirst() ? cursor.getString(0) : null;
        } catch (Exception e) {
            return null;
        }
    }

    /** The bytes at `uri` as a `byte[]`, or a `String` saying why they couldn't be read (they're
     *  over `max` bytes, say). Blocks while it reads. */
    public static Object readImage(Context c, String uri, int max) {
        String gone = "the app that copied it no longer offers it";
        try (InputStream in = c.getContentResolver().openInputStream(Uri.parse(uri))) {
            if (in == null) {
                return gone;
            }
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] chunk = new byte[64 * 1024];
            for (int n = in.read(chunk); n != -1; n = in.read(chunk)) {
                if (n > max - bytes.size()) {
                    return "the image is larger than " + max / (1024 * 1024) + " MB";
                }
                bytes.write(chunk, 0, n);
            }
            return bytes.toByteArray();
        } catch (FileNotFoundException | SecurityException e) {
            return gone;
        } catch (Exception e) {
            return e.getMessage() != null ? e.getMessage() : e.toString();
        } catch (OutOfMemoryError e) {
            return "there isn't enough memory for the image";
        }
    }

    /** Haptic feedback (`HapticFeedbackConstants`), as Android's own keys and controls give. */
    public static void haptic(final Activity activity, final int kind) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (view == null) {
                    return;
                }
                // CONFIRM (16) is new in Android 11; a long press's buzz stands in before it.
                int k = kind == 16 && android.os.Build.VERSION.SDK_INT < 30 ? 0 : kind;
                view.performHapticFeedback(k);
            }
        });
    }

    /** Whether the app may record from the microphone. */
    public static boolean hasMic(Activity activity) {
        return activity.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    /** Ask the user to let the app use the microphone. NativeActivity doesn't pass the answer
     *  on, so nex checks {@link #hasMic} again the next time it needs the mic. */
    public static void askMic(final Activity activity) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                activity.requestPermissions(new String[] { android.Manifest.permission.RECORD_AUDIO }, 1);
            }
        });
    }

    /** Add the (invisible, 1 px) view to the activity and give it focus. */
    public static void install(final Activity activity) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (view != null) {
                    return;
                }
                view = new NexInput(activity);
                activity.addContentView(view, new ViewGroup.LayoutParams(1, 1));
                view.requestFocus();
                watchKeyboard(activity.getWindow().getDecorView());
            }
        });
    }

    /**
     * Tell nex when the keyboard comes up or goes away. WindowInsets can say so directly only
     * from API 30; the visible part of the window works on every version: the keyboard is up
     * when it covers more than 15% of the screen (the navigation bar alone never does).
     */
    private static void watchKeyboard(final View root) {
        root.getViewTreeObserver().addOnGlobalLayoutListener(new ViewTreeObserver.OnGlobalLayoutListener() {
            @Override
            public void onGlobalLayout() {
                Rect free = new Rect();
                root.getWindowVisibleDisplayFrame(free);
                int height = root.getRootView().getHeight();
                if (height <= 0) {
                    return;
                }
                boolean visible = height - free.bottom > height * 0.15;
                if (lastVisible == null || lastVisible != visible) {
                    lastVisible = visible;
                    imeVisible(visible);
                }
            }
        });
    }

    /** Show or hide the on-screen keyboard, typing into this view. */
    public static void showKeyboard(final Activity activity, final boolean show) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (view == null) {
                    return;
                }
                InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
                if (show) {
                    view.requestFocus();
                    imm.showSoftInput(view, 0);
                } else {
                    imm.hideSoftInputFromWindow(view.getWindowToken(), 0);
                }
            }
        });
    }
}
