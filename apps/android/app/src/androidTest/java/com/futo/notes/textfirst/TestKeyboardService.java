package com.futo.notes.textfirst;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

/**
 * {@link TestKeyboard}'s service, declared in the androidTest manifest. It runs in the test APK's own process, which
 * has none of the libraries the app APK carries (androidx, the Kotlin runtime): platform APIs only, hence Java.
 */
public class TestKeyboardService extends InputMethodService {
    static final String ACTION_TYPE = "com.futo.notes.test.KEYBOARD_TYPE";
    static final String ACTION_TYPED = "com.futo.notes.test.KEYBOARD_TYPED";
    static final String EXTRA_TEXT = "text";
    static final String EXTRA_ACTION = "imeAction";
    static final String EXTRA_REPLY_TO = "replyTo";
    static final String EXTRA_SENT = "sent";

    private final Handler main = new Handler(Looper.getMainLooper());
    private final BroadcastReceiver commands = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            String text = intent.getStringExtra(EXTRA_TEXT);
            String replyTo = intent.getStringExtra(EXTRA_REPLY_TO);
            if (text == null || replyTo == null) return;
            int action = intent.getIntExtra(EXTRA_ACTION, EditorInfo.IME_ACTION_UNSPECIFIED);
            whenBound(action, SystemClock.uptimeMillis() + 10_000, text, replyTo);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        IntentFilter filter = new IntentFilter(ACTION_TYPE);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(commands, filter, Context.RECEIVER_EXPORTED);
        else registerReceiver(commands, filter);
    }

    @Override public void onDestroy() {
        unregisterReceiver(commands);
        main.removeCallbacksAndMessages(null);
        super.onDestroy();
    }

    // Shown like a keyboard, so the app sees the keyboard it expects (an emulator reports a hardware keyboard).
    @Override public boolean onEvaluateInputViewShown() { return true; }

    @Override public View onCreateInputView() {
        View view = new View(this);
        view.setMinimumHeight((int) (48 * getResources().getDisplayMetrics().density));
        return view;
    }

    /** Waits for the field the keyboard is bound to to have [action] (a table cell's is IME_ACTION_NONE). */
    private void whenBound(int action, long deadline, String text, String replyTo) {
        EditorInfo info = getCurrentInputEditorInfo();
        if (getCurrentInputStarted() && info != null && (info.imeOptions & EditorInfo.IME_MASK_ACTION) == action) type(text, 0, replyTo);
        else if (SystemClock.uptimeMillis() > deadline) reply(replyTo, -1);
        else main.postDelayed(() -> whenBound(action, deadline, text, replyTo), 16);
    }

    /** One character a turn of the main loop, each through the connection bound now, as a keyboard sends a key. */
    private void type(String text, int at, String replyTo) {
        if (at == text.length()) { reply(replyTo, at); return; }
        InputConnection connection = getCurrentInputConnection();
        char c = text.charAt(at);
        if (connection != null) {
            if (c == '\t' || c == '\n') {
                KeyEvent down = new KeyEvent(0, 0, KeyEvent.ACTION_DOWN, c == '\t' ? KeyEvent.KEYCODE_TAB : KeyEvent.KEYCODE_ENTER, 0);
                connection.sendKeyEvent(down);
                connection.sendKeyEvent(KeyEvent.changeAction(down, KeyEvent.ACTION_UP));
            } else {
                connection.commitText(String.valueOf(c), 1);
            }
        }
        main.post(() -> type(text, at + 1, replyTo));
    }

    private void reply(String replyTo, int sent) {
        sendBroadcast(new Intent(ACTION_TYPED).setPackage(replyTo).putExtra(EXTRA_SENT, sent));
    }
}
